//! Security Toolkit: the everyday tools of a security distribution, in
//! one window and in plain words (what each tool computes is in [`toolkit`]). Which
//! ports of a machine answer and what should not; how well a server's
//! HTTPS is set up; whether a domain's mail can be forged; the names
//! under a domain that certificate logs give away; how strong a password
//! is and whether it has leaked; what a hash is, and the checksums of a
//! file. Each finding says what to do, and the model explains how to fix
//! it, never how to attack.
//!
//! Ports of a machine other than this computer are tried only once the
//! user says it is theirs, or that they may test it.

pub mod download;
pub mod toolkit;

#[cfg(test)]
#[path = "../../vyron-panel/tests/stage/mod.rs"]
mod stage;

use download::{Looked, Reading};
use egui::{Color32, Frame, Id, Margin, RichText, ScrollArea, Ui};
use std::net::IpAddr;
use std::time::Duration;
use toolkit::{Finding, Level, dns, hashes, keys, mail, passwords, ports, subdomains, tls, traces};
use vyron_core::i18n::fill;
use vyron_core::{Language, Strings};
use vyron_panel::ai_job::AiJob;
use vyron_panel::host::{AnswerView, Host};
use vyron_panel::look::{Palette, mix};
use vyron_panel::modal::{self, chip};
use vyron_panel::task::{self, Ended, Task};

/// The tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    /// The ports of a machine.
    #[default]
    Ports,
    /// The TLS of a server.
    Tls,
    /// The DNS and mail of a domain.
    Dns,
    /// The names under a domain.
    Subdomains,
    /// Passwords.
    Passwords,
    /// Hashes and checksums.
    Hashes,
    /// The headers of an e-mail.
    Mail,
    /// Keys and certificates.
    Keys,
    /// The traces of attacks in a server's logs.
    Traces,
}

/// The names found under a domain, and their addresses.
pub type Names = Vec<(String, Vec<IpAddr>)>;

/// A port tried, and what answered.
type Tried = (u16, Option<ports::Open>);

/// The Security Toolkit window.
pub struct ToolkitState {
    /// Whether it is open.
    pub open: bool,
    /// The tab shown.
    pub tab: Tab,
    /// The machine, server or domain.
    pub target: String,
    /// The user says the machine is theirs, or that they may test it.
    pub allowed: bool,
    /// The machine they said it of.
    allowed_for: Option<String>,
    /// The ports to try.
    pub ports: String,
    /// The ports that answered.
    pub open_ports: Vec<ports::Open>,
    /// How many were tried, of how many.
    pub tried: (usize, usize),
    /// What the TLS of the server is.
    pub tls: Option<Result<tls::Report, String>>,
    /// What the DNS of the domain says.
    pub dns: Option<Result<dns::Domain, String>>,
    /// The names under the domain.
    pub names: Option<Result<Names, String>>,
    /// The password measured: kept in memory only, never saved.
    pub password: String,
    /// Whether it is shown.
    pub reveal: bool,
    /// How many times it leaked, for its SHA-1.
    pub pwned: Option<(String, Result<u64, String>)>,
    /// A password made at random: kept in memory only, like the one typed.
    pub generated: String,
    /// Its length.
    pub length: usize,
    /// Whether it has symbols.
    pub symbols: bool,
    /// A hash to recognise.
    pub hash: String,
    /// The checksums of the text typed.
    pub sums: Option<hashes::Sums>,
    /// What is known of the file chosen.
    pub file: Option<Looked>,
    /// The checksum expected.
    pub expected: String,
    /// The text whose checksums are computed.
    pub sum_text: String,
    /// The headers of an e-mail, pasted.
    pub mail: String,
    /// What they say, once read.
    pub headers: Option<mail::Headers>,
    /// Keys and certificates, pasted or opened: cleared when the window
    /// closes, as they may hold a private key.
    pub keys: String,
    /// The blocks found in them.
    pub key_items: Vec<keys::Item>,
    /// A log pasted.
    pub traces: String,
    /// What a log shows, and the name of its file.
    pub traces_report: Option<(String, traces::Report)>,
    /// What the model answers.
    pub ai: Option<AiJob>,
    focus: bool,
    file_job: Option<Reading>,
    traces_job: Option<(String, Task<Result<traces::Report, String>>)>,
    scan: Option<Task<(), Tried>>,
    tls_job: Option<Task<Result<tls::Report, String>>>,
    dns_job: Option<Task<Result<dns::Domain, String>>>,
    names_job: Option<Task<Result<Names, String>>>,
    pwned_job: Option<(String, Task<Result<u64, String>>)>,
}

impl Default for ToolkitState {
    fn default() -> Self {
        ToolkitState {
            open: false,
            tab: Tab::Ports,
            target: String::new(),
            allowed: false,
            allowed_for: None,
            ports: "top".into(),
            open_ports: Vec::new(),
            tried: (0, 0),
            tls: None,
            dns: None,
            names: None,
            password: String::new(),
            reveal: false,
            pwned: None,
            generated: String::new(),
            length: 20,
            symbols: true,
            hash: String::new(),
            sums: None,
            file: None,
            expected: String::new(),
            sum_text: String::new(),
            mail: String::new(),
            headers: None,
            keys: String::new(),
            key_items: Vec::new(),
            traces: String::new(),
            traces_report: None,
            traces_job: None,
            file_job: None,
            ai: None,
            focus: false,
            scan: None,
            tls_job: None,
            dns_job: None,
            names_job: None,
            pwned_job: None,
        }
    }
}

impl ToolkitState {
    /// The host typed.
    pub fn host(&self) -> String {
        toolkit::host_of(&self.target)
    }

    /// Whether the ports are being tried.
    pub fn scanning(&self) -> bool {
        self.scan.is_some()
    }

    /// Whether something runs in the background.
    pub fn busy(&self) -> bool {
        self.scan.is_some()
            || self.tls_job.is_some()
            || self.dns_job.is_some()
            || self.names_job.is_some()
            || self.pwned_job.is_some()
            || self.traces_job.is_some()
            || self.file_job.is_some()
    }

    /// Whether the ports may be tried: a host, and this computer or a
    /// machine the user said they may test.
    pub fn may_scan(&self) -> bool {
        let host = self.host();
        toolkit::valid_host(&host)
            && ports::parse(&self.ports).is_some()
            && (toolkit::is_loopback(&host) || (self.allowed && self.leave_holds(&host)))
    }

    /// Keeps the leave given with the machine it was given for: another one
    /// in the field, and it is asked again.
    fn keep_leave(&mut self) {
        let host = self.host();
        self.allowed &= self.leave_holds(&host);
        self.allowed_for = self.allowed.then_some(host);
    }

    /// Whether the leave given, if any, was for this machine.
    fn leave_holds(&self, host: &str) -> bool {
        self.allowed_for.as_ref().is_none_or(|h| h == host)
    }

    /// What was found in the tab shown.
    pub fn findings(&self) -> Vec<Finding> {
        match self.tab {
            Tab::Ports => {
                let public = !toolkit::is_loopback(&self.host());
                let mut f: Vec<Finding> = self
                    .open_ports
                    .iter()
                    .filter_map(|o| ports::risk(o.port, public))
                    .collect();
                f.sort_by_key(|f| f.level);
                f
            }
            Tab::Tls => match &self.tls {
                Some(Ok(r)) => tls::findings(r, now()),
                _ => Vec::new(),
            },
            Tab::Dns => match &self.dns {
                Some(Ok(d)) => dns::findings(d),
                _ => Vec::new(),
            },
            Tab::Mail => self
                .headers
                .as_ref()
                .map(mail::findings)
                .unwrap_or_default(),
            Tab::Keys => keys::findings(&self.key_items, now()),
            Tab::Traces => self
                .traces_report
                .as_ref()
                .map(|(_, r)| traces::findings(r))
                .unwrap_or_default(),
            _ => Vec::new(),
        }
    }
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// The title and advice of a finding.
pub fn texts(t: &Strings, id: &str) -> (&'static str, &'static str) {
    match id {
        "p_telnet" => (t.tk_p_telnet, t.tk_pa_telnet),
        "p_ftp" => (t.tk_p_ftp, t.tk_pa_ftp),
        "p_smb" => (t.tk_p_smb, t.tk_pa_smb),
        "p_vnc" => (t.tk_p_vnc, t.tk_pa_vnc),
        "p_docker" => (t.tk_p_docker, t.tk_pa_docker),
        "p_database" => (t.tk_p_database, t.tk_pa_database),
        "p_remote_desktop" => (t.tk_p_remote_desktop, t.tk_pa_remote_desktop),
        "p_cluster" => (t.tk_p_cluster, t.tk_pa_cluster),
        "p_internal" => (t.tk_p_internal, t.tk_pa_internal),
        "p_mail_clear" => (t.tk_p_mail_clear, t.tk_pa_mail_clear),
        "p_http" => (t.tk_p_http, t.tk_pa_http),
        "p_ssh" => (t.tk_p_ssh, t.tk_pa_ssh),
        "p_dev" => (t.tk_p_dev, t.tk_pa_dev),
        "tls_untrusted" => (t.tk_tls_untrusted, t.tk_tlsa_untrusted),
        "tls_trusted" => (t.tk_tls_trusted, ""),
        "tls_expired" => (t.tk_tls_expired, t.tk_tlsa_expired),
        "tls_expiring" => (t.tk_tls_expiring, t.tk_tlsa_expired),
        "tls_valid" => (t.tk_tls_valid, ""),
        "tls_not_yet" => (t.tk_tls_not_yet, t.tk_tlsa_not_yet),
        "tls_weak_key" => (t.tk_tls_weak_key, t.tk_tlsa_weak_key),
        "tls_weak_signature" => (t.tk_tls_weak_signature, t.tk_tlsa_weak_signature),
        "tls_self_signed" => (t.tk_tls_self_signed, t.tk_tlsa_self_signed),
        "tls_old_versions" => (t.tk_tls_old_versions, t.tk_tlsa_old_versions),
        "tls_no_13" => (t.tk_tls_no_13, t.tk_tlsa_no_13),
        "dns_no_mx" => (t.tk_dns_no_mx, t.tk_dnsa_no_mx),
        "spf_missing" => (t.tk_spf_missing, t.tk_spfa_missing),
        "spf_ok" => (t.tk_spf_ok, ""),
        "spf_soft" => (t.tk_spf_soft, t.tk_spfa_soft),
        "spf_open" => (t.tk_spf_open, t.tk_spfa_open),
        "spf_lookups" => (t.tk_spf_lookups, t.tk_spfa_lookups),
        "spf_many" => (t.tk_spf_many, t.tk_spfa_many),
        "dmarc_missing" => (t.tk_dmarc_missing, t.tk_dmarca_missing),
        "dmarc_ok" => (t.tk_dmarc_ok, ""),
        "dmarc_none" => (t.tk_dmarc_none, t.tk_dmarca_none),
        "dmarc_no_reports" => (t.tk_dmarc_no_reports, t.tk_dmarca_no_reports),
        "dkim_unknown" => (t.tk_dkim_unknown, t.tk_dkima_unknown),
        "dkim_ok" => (t.tk_dkim_ok, ""),
        "mta_sts_missing" => (t.tk_mta_sts_missing, t.tk_mta_stsa_missing),
        "caa_missing" => (t.tk_caa_missing, t.tk_caaa_missing),
        "caa_ok" => (t.tk_caa_ok, ""),
        "dnssec_ok" => (t.tk_dnssec_ok, ""),
        "dnssec_off" => (t.tk_dnssec_off, t.tk_dnsseca_off),
        "mail_spf_fail" => (t.tk_mail_spf_fail, t.tk_maila_spf_fail),
        "mail_dkim_fail" => (t.tk_mail_dkim_fail, t.tk_maila_dkim_fail),
        "mail_dmarc_fail" => (t.tk_mail_dmarc_fail, t.tk_maila_dmarc_fail),
        "mail_auth_missing" => (t.tk_mail_auth_missing, t.tk_maila_auth_missing),
        "mail_auth_ok" => (t.tk_mail_auth_ok, ""),
        "mail_dkim_other" => (t.tk_mail_dkim_other, t.tk_maila_dkim_other),
        "mail_reply_to" => (t.tk_mail_reply_to, t.tk_maila_reply_to),
        "mail_return_path" => (t.tk_mail_return_path, t.tk_maila_return_path),
        "mail_display_name" => (t.tk_mail_display_name, t.tk_maila_display_name),
        "mail_lookalike" => (t.tk_mail_lookalike, t.tk_maila_lookalike),
        "mail_delay" => (t.tk_mail_delay, t.tk_maila_delay),
        "key_private" => (t.tk_key_private, t.tk_keya_private),
        "key_private_protected" => (t.tk_key_private_protected, t.tk_keya_private_protected),
        "key_weak" => (t.tk_key_weak, t.tk_keya_weak),
        "trace_bruteforce" => (t.tk_trace_bruteforce, t.tk_tracea_bruteforce),
        "trace_breach" => (t.tk_trace_breach, t.tk_tracea_breach),
        "trace_root_login" => (t.tk_trace_root_login, t.tk_tracea_root_login),
        "trace_password_login" => (t.tk_trace_password_login, t.tk_tracea_password_login),
        "trace_exposed" => (t.tk_trace_exposed, t.tk_tracea_exposed),
        "trace_probes" => (t.tk_trace_probes, t.tk_tracea_probes),
        "trace_injection" => (t.tk_trace_injection, t.tk_tracea_injection),
        "trace_scanners" => (t.tk_trace_scanners, t.tk_tracea_scanners),
        "trace_ok" => (t.tk_trace_ok, ""),
        _ => ("", ""),
    }
}

/// What weakens a password, in words.
pub fn warning_text(t: &Strings, id: &str) -> &'static str {
    match id {
        "short" => t.tk_pw_short,
        "common" => t.tk_pw_common,
        "word_digits" => t.tk_pw_word_digits,
        "sequence" => t.tk_pw_sequence,
        "repeat" => t.tk_pw_repeat,
        "date" => t.tk_pw_date,
        "one_kind" => t.tk_pw_one_kind,
        _ => "",
    }
}

/// Why a check failed, in the language of the interface.
fn failure_text(t: &Strings, error: &str) -> String {
    let unknown = [": NXDOMAIN", ": no address"];
    if let Some(host) = unknown.iter().find_map(|end| error.strip_suffix(end)) {
        return fill(t.tk_unknown_host, &[&host]);
    }
    if tls::not_agreed(error) {
        return fill(t.tk_tls_not_agreed, &[&error]);
    }
    // One cause a line: the names under a domain are asked of two places.
    let mut causes: Vec<String> = error.lines().map(|line| t.plain(line)).collect();
    causes.dedup();
    fill(t.tk_failed, &[&causes.join("\n")])
}

/// A time, in words: `3 hours`, `centuries`.
pub fn duration_text(t: &Strings, seconds: f64) -> String {
    let units: [(f64, &str); 5] = [
        (60.0, t.tk_minutes),
        (3600.0, t.tk_hours),
        (86_400.0, t.tk_days),
        (31_557_600.0, t.tk_years),
        (f64::INFINITY, ""),
    ];
    if seconds < 1.0 {
        return t.tk_instant.to_owned();
    }
    if seconds < 60.0 {
        return fill(t.tk_seconds, &[&(seconds.round() as u64)]);
    }
    if seconds > 31_557_600.0 * 1000.0 {
        return t.tk_centuries.to_owned();
    }
    let mut best = (60.0, t.tk_minutes);
    for (size, name) in units {
        if seconds >= size && !name.is_empty() {
            best = (size, name);
        }
    }
    fill(best.1, &[&((seconds / best.0).round() as u64)])
}

fn level_colour(level: Level, colors: &Palette) -> Color32 {
    match level {
        Level::Bad => colors.error,
        Level::Warn => colors.warning,
        Level::Info => colors.info,
        Level::Good => colors.success,
    }
}

fn level_text(t: &Strings, level: Level) -> &'static str {
    match level {
        Level::Bad => t.tk_bad,
        Level::Warn => t.tk_warn,
        Level::Info => t.sl_info,
        Level::Good => t.tk_good,
    }
}

fn score_text(t: &Strings, score: u8) -> &'static str {
    match score {
        0 => t.tk_score_0,
        1 => t.tk_score_1,
        2 => t.tk_score_2,
        3 => t.tk_score_3,
        _ => t.tk_score_4,
    }
}

/// What the tab shown found, in Markdown: for the model and the editor.
/// Passwords never go in it.
pub fn report(s: &ToolkitState, t: &Strings) -> String {
    let mut out = String::new();
    let host = s.host();
    match s.tab {
        Tab::Ports => {
            out.push_str(&format!("# {} — {host}\n\n", t.tk_tab_ports));
            for o in &s.open_ports {
                out.push_str(&format!(
                    "- {}/tcp {} {}\n",
                    o.port,
                    o.service,
                    o.banner
                        .as_deref()
                        .map(|b| format!("— `{}`", b.replace('`', "'")))
                        .unwrap_or_default()
                ));
            }
        }
        Tab::Tls => {
            out.push_str(&format!("# {} — {host}\n\n", t.tk_tab_tls));
            if let Some(Ok(r)) = &s.tls {
                out.push_str(&format!(
                    "- {}: {} · {}\n",
                    t.tk_protocol, r.protocol, r.cipher
                ));
                for (v, a) in &r.versions {
                    let said = match a {
                        Some(true) => t.tk_accepted,
                        Some(false) => t.tk_refused,
                        None => "?",
                    };
                    out.push_str(&format!("- {v}: {said}\n"));
                }
                for c in &r.chain {
                    out.push_str(&format!(
                        "- {} ← {} ({} {}, {})\n",
                        c.subject, c.issuer, c.key, c.bits, c.signature
                    ));
                }
            }
        }
        Tab::Dns => {
            out.push_str(&format!("# {} — {host}\n\n", t.tk_tab_dns));
            if let Some(Ok(d)) = &s.dns {
                for (k, v) in [
                    ("MX", &d.mx),
                    ("SPF", &d.spf),
                    ("DMARC", &d.dmarc),
                    ("CAA", &d.caa),
                    ("NS", &d.ns),
                ] {
                    for r in v {
                        out.push_str(&format!("- {k}: `{r}`\n"));
                    }
                }
                for (sel, _) in &d.dkim {
                    out.push_str(&format!("- DKIM: {sel}\n"));
                }
                out.push_str(&format!("- DNSSEC: {}\n", d.dnssec));
            }
        }
        Tab::Subdomains => {
            out.push_str(&format!("# {} — {host}\n\n", t.tk_tab_subdomains));
            if let Some(Ok(names)) = &s.names {
                for (n, ips) in names.iter().take(300) {
                    let ips: Vec<String> = ips.iter().map(|i| i.to_string()).collect();
                    out.push_str(&format!("- {n} {}\n", ips.join(", ")));
                }
            }
        }
        Tab::Mail => {
            out.push_str(&format!("# {}\n\n", t.tk_tab_mail));
            if let Some(h) = &s.headers {
                out.push_str(&format!(
                    "- {}: {} <{}>\n",
                    t.tk_mail_from, h.from_name, h.from
                ));
                if let Some(a) = &h.reply_to {
                    out.push_str(&format!("- {}: {a}\n", t.tk_mail_reply));
                }
                if let Some(a) = &h.return_path {
                    out.push_str(&format!("- {}: {a}\n", t.tk_mail_bounce));
                }
                out.push_str(&format!("- {}: {}\n", t.tk_mail_subject, h.subject));
                for (k, v) in [("SPF", &h.spf), ("DKIM", &h.dkim), ("DMARC", &h.dmarc)] {
                    out.push_str(&format!("- {k}: {}\n", v.as_deref().unwrap_or("?")));
                }
                if !h.signed_by.is_empty() {
                    out.push_str(&format!(
                        "- {}: {}\n",
                        t.tk_mail_signed,
                        h.signed_by.join(", ")
                    ));
                }
                out.push_str(&format!("\n## {}\n\n", t.tk_mail_route));
                for (i, hop) in h.hops.iter().enumerate() {
                    out.push_str(&format!(
                        "{}. {} {} → {}{}\n",
                        i + 1,
                        hop.from,
                        hop.ip
                            .as_deref()
                            .map(|a| format!("[{a}]"))
                            .unwrap_or_default(),
                        hop.by,
                        hop.delay.map(|d| format!(" (+{d} s)")).unwrap_or_default()
                    ));
                }
            }
        }
        Tab::Keys => {
            // What each block is, never its content.
            out.push_str(&format!("# {}\n\n", t.tk_tab_keys));
            for item in &s.key_items {
                out.push_str(&format!(
                    "- #{} {}\n",
                    item.index,
                    key_summary(t, &item.kind)
                ));
            }
        }
        Tab::Traces => {
            if let Some((name, r)) = &s.traces_report {
                // A pasted log has no file to name.
                let name = if name.is_empty() {
                    t.tk_traces_pasted
                } else {
                    name
                };
                out.push_str(&format!("# {} — {name}\n\n", t.tk_tab_traces));
                out.push_str(&fill(
                    t.tk_traces_read,
                    &[&r.lines, &r.auth_lines, &r.web_lines],
                ));
                out.push_str("\n\n");
                for src in r.sources.iter().take(20) {
                    let users: Vec<&str> = src.users.iter().take(5).map(String::as_str).collect();
                    let attacks: Vec<&str> = src.attacks.iter().map(|a| a.name()).collect();
                    out.push_str(&format!(
                        "- {}: {} {}, {} {}, {} {}{}{}\n",
                        src.ip,
                        src.failures,
                        t.tk_traces_failures,
                        src.probes,
                        t.tk_traces_probes,
                        src.injections,
                        t.tk_traces_attacks,
                        if users.is_empty() {
                            String::new()
                        } else {
                            format!(" ({})", users.join(", "))
                        },
                        if attacks.is_empty() {
                            String::new()
                        } else {
                            format!(" [{}]", attacks.join(", "))
                        }
                    ));
                }
                if !r.samples.is_empty() {
                    out.push_str("\n```\n");
                    for (_, line) in r.samples.iter().take(10) {
                        out.push_str(&line.replace("```", "'''"));
                        out.push('\n');
                    }
                    out.push_str("```\n");
                }
            }
        }
        Tab::Passwords | Tab::Hashes => {}
    }
    let findings = s.findings();
    if !findings.is_empty() {
        out.push('\n');
        for f in findings {
            let (title, advice) = texts(t, f.id);
            out.push_str(&format!("## {} — {title}\n\n", level_text(t, f.level)));
            if !f.detail.is_empty() {
                out.push_str(&format!("`{}`\n\n", f.detail.replace('`', "'")));
            }
            if !advice.is_empty() {
                out.push_str(&format!("{advice}\n\n"));
            }
        }
    }
    out
}

/// What a block is, in a line: never what it holds.
pub fn key_summary(t: &Strings, kind: &keys::Kind) -> String {
    match kind {
        keys::Kind::Certificate(c) => {
            let until = jiff::Timestamp::from_second(c.not_after)
                .map(|ts| ts.strftime("%Y-%m-%d").to_string())
                .unwrap_or_default();
            format!(
                "{} — {} · {} {} · {} · {}",
                t.tk_keys_certificate,
                c.subject,
                c.key,
                c.bits,
                c.signature,
                fill(t.tk_keys_until, &[&until])
            )
        }
        keys::Kind::Request => t.tk_keys_request.to_owned(),
        keys::Kind::PublicKey(a, bits) => format!("{} — {a} {bits}", t.tk_keys_public),
        keys::Kind::PrivateKey { label, .. } => format!("{} — {label}", t.tk_keys_private),
        keys::Kind::SshPublic {
            algorithm,
            bits,
            comment,
        } => format!("{} — {algorithm} {bits} {comment}", t.tk_keys_ssh)
            .trim_end()
            .to_owned(),
        keys::Kind::Other(label) => format!("{} — {label}", t.tk_keys_other),
    }
}

/// The most of a log read: its end, where the latest traces are.
const LOG_LIMIT: u64 = 32 << 20;

/// The end of a file, at most `limit` bytes, from the start of a line.
fn read_end(path: &std::path::Path, limit: u64) -> std::io::Result<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path)?;
    let size = file.metadata()?.len();
    let start = size.saturating_sub(limit);
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.take(limit).read_to_end(&mut bytes)?;
    let mut text = String::from_utf8_lossy(&bytes).into_owned();
    if start > 0
        && let Some(i) = text.find('\n')
    {
        text.drain(..=i);
    }
    Ok(text)
}

/// What a job of the tab `tab` gave, or the error of one that stopped
/// before its end.
fn given<T>(ended: Ended<Result<T, String>>, app: &dyn Host, tab: &str) -> Result<T, String> {
    task::done_or(ended, &fill(app.strings().task_lost, &[&tab]))
}

/// The field of the password, and the one of the keys.
const PASSWORD_FIELD: &str = "vyron-toolkit-password";
const KEYS_FIELD: &str = "vyron-toolkit-keys-text";

#[derive(Default)]
struct Asked {
    scan: bool,
    stop: bool,
    tls: bool,
    dns: bool,
    names: bool,
    pwned: bool,
    ai: bool,
    to_editor: bool,
    report: bool,
    file: bool,
    keys_file: bool,
    traces_file: bool,
    rules: bool,
    copy: Option<String>,
    /// How the window shows an answer of the model.
    answer_view: Option<AnswerView>,
}

impl ToolkitState {
    /// Opens the window, on the machine of `site` (the address of the
    /// Security Lab) when no machine is typed yet.
    pub fn show(&mut self, site: &str) {
        self.open = true;
        self.focus = true;
        if self.target.is_empty() && !site.trim().is_empty() {
            self.target = toolkit::host_of(site);
        }
    }

    /// Forgets the passwords and the keys, which may be private, and what
    /// was read from them.
    fn forget_secrets(&mut self, ctx: &egui::Context) {
        self.password.clear();
        self.generated.clear();
        self.pwned = None;
        self.pwned_job = None;
        self.keys.clear();
        self.key_items.clear();
        if self.tab == Tab::Keys {
            self.ai = None;
        }
        // Their fields keep what was typed, for undo.
        for field in [PASSWORD_FIELD, KEYS_FIELD] {
            egui::text_edit::TextEditState::default().store(ctx, Id::unique(field));
        }
    }

    fn start_scan(&mut self, app: &mut dyn Host) {
        let s = &mut *self;
        if !s.may_scan() || s.scanning() {
            return;
        }
        let host = s.host();
        let Some(list) = ports::parse(&s.ports) else {
            return;
        };
        let Some(address) = ports::resolve(&host) else {
            app.say(
                vyron_core::log::Level::Error,
                fill(app.strings().tk_unknown_host, &[&host]),
            );
            return;
        };
        let s = &mut *self;
        s.open_ports.clear();
        s.tried = (0, list.len());
        s.ai = None;
        // Politer with machines elsewhere.
        let options = ports::Options {
            workers: if toolkit::is_private(&host) { 64 } else { 24 },
            ..ports::Options::default()
        };
        self.scan = Some(Task::spawn(
            "vyron-toolkit-ports",
            &app.repaint(),
            move |w| {
                ports::scan(
                    address,
                    &host,
                    &list,
                    options,
                    w.stop_flag(),
                    &|port, open| {
                        w.send((port, open));
                    },
                );
            },
        ));
    }

    fn start_tls(&mut self, app: &mut dyn Host) {
        let s = &mut *self;
        let host = s.host();
        if !toolkit::valid_host(&host) || s.tls_job.is_some() {
            return;
        }
        let port = toolkit::port_of(&s.target).unwrap_or(443);
        s.tls = None;
        s.ai = None;
        s.tls_job = Some(Task::spawn(
            "vyron-toolkit-tls",
            &app.repaint(),
            move |_| tls::check(&host, port, Duration::from_secs(8)),
        ));
    }

    fn start_dns(&mut self, app: &mut dyn Host) {
        let s = &mut *self;
        let host = s.host();
        if !toolkit::valid_host(&host) || s.dns_job.is_some() || host.parse::<IpAddr>().is_ok() {
            return;
        }
        s.dns = None;
        s.ai = None;
        s.dns_job = Some(Task::spawn(
            "vyron-toolkit-dns",
            &app.repaint(),
            move |_| dns::lookup(&host),
        ));
    }

    fn start_names(&mut self, app: &mut dyn Host) {
        let s = &mut *self;
        let host = s.host();
        if !toolkit::valid_host(&host) || s.names_job.is_some() || host.parse::<IpAddr>().is_ok() {
            return;
        }
        s.names = None;
        s.ai = None;
        s.names_job = Some(Task::spawn(
            "vyron-toolkit-names",
            &app.repaint(),
            move |_| {
                let names = subdomains::find(&host)?;
                // Which still answer: a few at a time.
                let names: Vec<String> = names.into_iter().take(400).collect();
                let resolved: Names = std::thread::scope(|scope| {
                    let chunks: Vec<_> = names
                        .chunks(names.len().div_ceil(16).max(1))
                        .map(|chunk| {
                            scope.spawn(move || {
                                chunk
                                    .iter()
                                    .map(|n| (n.clone(), subdomains::resolve(n)))
                                    .collect::<Names>()
                            })
                        })
                        .collect();
                    chunks
                        .into_iter()
                        .flat_map(|h| h.join().unwrap_or_default())
                        .collect()
                });
                Ok(resolved)
            },
        ));
    }

    fn start_pwned(&mut self, app: &mut dyn Host) {
        let s = &mut *self;
        if s.password.is_empty() || s.pwned_job.is_some() {
            return;
        }
        let pw = s.password.clone();
        let key = passwords::sha1_hex(&pw);
        s.pwned = None;
        let job = Task::spawn("vyron-toolkit-pwned", &app.repaint(), move |_| {
            passwords::pwned(&pw)
        });
        self.pwned_job = Some((key, job));
    }

    fn checksum_file(&mut self, app: &mut dyn Host) {
        let Some(path) = app.pick_file() else {
            return;
        };
        // One already read is of no use any more.
        if let Some(reading) = self.file_job.take() {
            reading.stop();
        }
        self.clear_sums();
        self.sum_text.clear();
        self.file_job = Some(Reading::start(path, &app.repaint()));
    }

    fn clear_sums(&mut self) {
        self.sums = None;
        self.file = None;
    }

    fn open_keys_file(&mut self, app: &mut dyn Host) {
        let Some(path) = app.pick_file() else {
            return;
        };
        match std::fs::read(&path) {
            Ok(bytes) => {
                let s = &mut *self;
                s.keys = keys::as_text(&bytes);
                s.key_items = keys::parse(&s.keys);
                s.ai = None;
            }
            Err(e) => app.say(
                vyron_core::log::Level::Error,
                format!("{}: {e}", path.display()),
            ),
        }
    }

    fn open_traces_file(&mut self, app: &mut dyn Host) {
        if self.traces_job.is_some() {
            return;
        }
        let Some(path) = app.pick_file() else {
            return;
        };
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let s = &mut *self;
        s.ai = None;
        s.traces.clear();
        s.traces_report = None;
        let job = Task::spawn("vyron-toolkit-traces", &app.repaint(), move |_| {
            read_end(&path, LOG_LIMIT)
                .map(|text| traces::analyse(&text))
                .map_err(|e| format!("{}: {e}", path.display()))
        });
        s.traces_job = Some((name, job));
    }

    /// Takes what the tools found, and what the model answers.
    pub fn poll(&mut self, app: &mut dyn Host) {
        let s = &mut *self;
        let t = app.strings();
        if let Some(job) = &mut s.scan {
            for (_, open) in job.items() {
                s.tried.0 += 1;
                if let Some(o) = open {
                    s.open_ports.push(o);
                    s.open_ports.sort_by_key(|o| o.port);
                }
            }
            if let Some(ended) = job.poll() {
                s.scan = None;
                if ended == Ended::Lost {
                    app.say(
                        vyron_core::log::Level::Error,
                        fill(t.task_lost, &[&t.tk_tab_ports]),
                    );
                }
            }
        }
        if let Some(ended) = s.tls_job.as_mut().and_then(Task::poll) {
            s.tls = Some(given(ended, app, t.tk_tab_tls));
            s.tls_job = None;
        }
        if let Some(ended) = s.dns_job.as_mut().and_then(Task::poll) {
            s.dns = Some(given(ended, app, t.tk_tab_dns));
            s.dns_job = None;
        }
        if let Some(ended) = s.names_job.as_mut().and_then(Task::poll) {
            s.names = Some(given(ended, app, t.tk_tab_subdomains));
            s.names_job = None;
        }
        if let Some((key, job)) = &mut s.pwned_job
            && let Some(ended) = job.poll()
        {
            s.pwned = Some((key.clone(), given(ended, app, t.tk_tab_passwords)));
            s.pwned_job = None;
        }
        if let Some(ended) = s.file_job.as_mut().and_then(Reading::poll) {
            s.file_job = None;
            match given(ended, app, t.tk_tab_hashes) {
                Ok(looked) => s.file = looked,
                Err(e) => app.say(vyron_core::log::Level::Error, e),
            }
        }
        if let Some((name, job)) = &mut s.traces_job
            && let Some(ended) = job.poll()
        {
            let name = name.clone();
            s.traces_job = None;
            match given(ended, app, t.tk_tab_traces) {
                Ok(report) => s.traces_report = Some((name, report)),
                Err(e) => app.say(vyron_core::log::Level::Error, e),
            }
            return;
        }
        if let Some(job) = &mut s.ai {
            job.poll();
        }
    }

    fn ask_toolkit_ai(&mut self, app: &mut dyn Host) {
        let t = app.strings();
        let q = report(self, t);
        let job = app.ask_ai(t.tk_ai_system, q);
        self.ai = Some(job);
    }
}

/// The window.
/// True when it was closed: the editor takes the keys again.
pub fn window(
    state: &mut ToolkitState,
    host: &mut dyn Host,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    if !state.open {
        return false;
    }
    let mut asked = Asked {
        answer_view: Some(host.answer_view()),
        ..Asked::default()
    };
    let header = modal::show(
        ctx,
        "vyron-security-toolkit",
        t,
        colors,
        (vyron_panel::icons::SHIELD, t.tk_title, t.tk_subtitle),
        (1120.0, 820.0),
        None,
        |ui| {
            ui.horizontal(|ui| {
                for (tab, label) in [
                    (Tab::Ports, t.tk_tab_ports),
                    (Tab::Tls, t.tk_tab_tls),
                    (Tab::Dns, t.tk_tab_dns),
                    (Tab::Subdomains, t.tk_tab_subdomains),
                    (Tab::Passwords, t.tk_tab_passwords),
                    (Tab::Hashes, t.tk_tab_hashes),
                    (Tab::Mail, t.tk_tab_mail),
                    (Tab::Keys, t.tk_tab_keys),
                    (Tab::Traces, t.tk_tab_traces),
                ] {
                    if ui.selectable_label(state.tab == tab, label).clicked() && state.tab != tab {
                        state.tab = tab;
                        state.ai = None;
                        state.focus = true;
                    }
                }
            });
            ui.separator();
            match state.tab {
                Tab::Ports => ports_tab(ui, state, t, colors, &mut asked),
                Tab::Tls => tls_tab(ui, state, t, colors, &mut asked),
                Tab::Dns => dns_tab(ui, state, t, colors, &mut asked),
                Tab::Subdomains => names_tab(ui, state, t, colors, &mut asked),
                Tab::Passwords => passwords_tab(ui, state, t, colors, &mut asked),
                Tab::Hashes => hashes_tab(ui, state, t, colors, &mut asked),
                Tab::Mail => mail_tab(ui, state, t, colors, &mut asked),
                Tab::Keys => keys_tab(ui, state, t, colors, &mut asked),
                Tab::Traces => traces_tab(ui, state, t, colors, &mut asked),
            }
        },
    );
    if asked.scan {
        state.start_scan(host);
    }
    if asked.stop
        && let Some(job) = &state.scan
    {
        job.stop();
    }
    if asked.tls {
        state.start_tls(host);
    }
    if asked.dns {
        state.start_dns(host);
    }
    if asked.names {
        state.start_names(host);
    }
    if asked.pwned {
        state.start_pwned(host);
    }
    if asked.file {
        state.checksum_file(host);
    }
    if asked.keys_file {
        state.open_keys_file(host);
    }
    if asked.traces_file {
        state.open_traces_file(host);
    }
    if asked.rules
        && let Some((_, r)) = &state.traces_report
    {
        let text = traces::block_rules(r);
        state.open = false;
        host.open_scratch(&text, Language::Shell);
    }
    if asked.ai {
        state.ask_toolkit_ai(host);
    }
    if let Some(text) = asked.copy {
        ctx.copy_text(text);
        host.say(vyron_core::log::Level::Info, t.gm_copied.to_owned());
    }
    if asked.report {
        let text = report(&*state, t);
        state.open = false;
        host.open_scratch(&text, Language::Markdown);
    }
    if asked.to_editor
        && let Some(job) = &state.ai
    {
        let text = job.answer.clone();
        state.open = false;
        host.open_scratch(&text, Language::Markdown);
    }
    if header.close {
        let s = &mut *state;
        s.open = false;
        if let Some(job) = &mut s.ai {
            job.stop();
        }
    }
    // Whatever closed it: the cross, Escape, or a text opened in the editor.
    if !state.open {
        state.forget_secrets(ctx);
    }
    header.close
}

fn intro(ui: &mut Ui, text: &str, colors: &Palette) {
    ui.add(egui::Label::new(RichText::new(text).size(12.0).color(colors.text_muted)).wrap());
    ui.add_space(6.0);
}

/// The field of the machine or domain, and the button of the tab.
fn target_row(
    ui: &mut Ui,
    s: &mut ToolkitState,
    t: &Strings,
    colors: &Palette,
    hint: &str,
    extra: impl FnOnce(&mut Ui, &mut ToolkitState) -> bool,
) -> bool {
    let mut go = false;
    ui.horizontal(|ui| {
        let r = ui.add(
            egui::TextEdit::singleline(&mut s.target)
                .hint_text(hint)
                .font(egui::TextStyle::Monospace)
                .desired_width(340.0),
        );
        if std::mem::take(&mut s.focus) {
            r.request_focus();
        }
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        go = extra(ui, s) || enter;
        let host = s.host();
        if !s.target.trim().is_empty() && !toolkit::valid_host(&host) {
            ui.label(RichText::new(t.tk_invalid_target).color(colors.warning));
        }
    });
    go
}

/// The button of a tab that asks about a domain. An address is not one:
/// said beside it, as Enter in the field does nothing either.
fn domain_button(ui: &mut Ui, host: &str, label: &str, t: &Strings, colors: &Palette) -> bool {
    let address = host.parse::<IpAddr>().is_ok();
    let clicked = ui
        .add_enabled(
            toolkit::valid_host(host) && !address,
            egui::Button::new(format!("{}  {label}", vyron_panel::icons::SEARCH)),
        )
        .clicked();
    if address {
        ui.label(RichText::new(t.tk_needs_domain).color(colors.warning));
    }
    clicked
}

/// The findings, each with its advice.
fn findings_list(ui: &mut Ui, findings: &[Finding], t: &Strings, colors: &Palette) {
    for f in findings {
        let (title, advice) = texts(t, f.id);
        let color = level_colour(f.level, colors);
        Frame::new()
            .fill(mix(colors.background, color, 0.07))
            .corner_radius(6)
            .inner_margin(Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    chip(ui, level_text(t, f.level), color, colors);
                    ui.label(RichText::new(title).strong().color(colors.text));
                    if !f.detail.is_empty() && f.detail.chars().count() < 60 {
                        ui.label(
                            RichText::new(&f.detail)
                                .monospace()
                                .color(colors.text_muted),
                        );
                    }
                });
                if !f.detail.is_empty() && f.detail.chars().count() >= 60 {
                    ui.add(
                        egui::Label::new(
                            RichText::new(&f.detail)
                                .monospace()
                                .size(11.0)
                                .color(colors.text_muted),
                        )
                        .wrap(),
                    );
                }
                if !advice.is_empty() {
                    ui.add(
                        egui::Label::new(RichText::new(advice).size(12.0).color(colors.text))
                            .wrap(),
                    );
                }
            });
        ui.add_space(4.0);
    }
}

/// The buttons of the model and the report, and its answer.
fn ai_row(
    ui: &mut Ui,
    s: &ToolkitState,
    ready: bool,
    t: &'static Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    ui.add_space(6.0);
    let busy = vyron_panel::ai_job::writing(s.ai.as_ref());
    ui.horizontal(|ui| {
        if ui
            .add_enabled(
                ready && !busy,
                egui::Button::new(format!("{}  {}", vyron_panel::icons::SPARKLE, t.tk_ai)),
            )
            .clicked()
        {
            asked.ai = true;
        }
        if ui
            .add_enabled(
                ready,
                egui::Button::new(format!("{}  {}", vyron_panel::icons::SAVE, t.sl_report)),
            )
            .clicked()
        {
            asked.report = true;
        }
        if s.ai
            .as_ref()
            .is_some_and(|j| j.done && !j.answer.is_empty())
            && ui.button(t.ms_to_editor).clicked()
        {
            asked.to_editor = true;
        }
    });
    if let Some(job) = &s.ai {
        ui.add_space(4.0);
        match asked.answer_view {
            Some(view) => view(ui, job, t, colors),
            None => {
                ui.label(&job.answer);
            }
        }
    }
}

fn ports_tab(
    ui: &mut Ui,
    s: &mut ToolkitState,
    t: &'static Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    intro(ui, t.tk_ports_intro, colors);
    let go = target_row(ui, s, t, colors, t.tk_host_hint, |ui, s| {
        let l = ui.label(t.tk_ports);
        ui.add(egui::TextEdit::singleline(&mut s.ports).desired_width(150.0))
            .labelled_by(l.id)
            .on_hover_text(t.tk_ports_hint);
        if s.scanning() {
            vyron_panel::spinner::spinner(ui);
            ui.label(
                RichText::new(fill(t.tk_scanning, &[&s.tried.0, &s.tried.1]))
                    .color(colors.text_muted),
            );
            if ui
                .button(format!("{}  {}", vyron_panel::icons::STOP, t.sl_stop))
                .clicked()
            {
                asked.stop = true;
            }
            false
        } else {
            ui.add_enabled(
                s.may_scan(),
                egui::Button::new(format!("{}  {}", vyron_panel::icons::SHIELD, t.tk_scan)),
            )
            .clicked()
        }
    });
    if go && s.may_scan() && !s.scanning() {
        asked.scan = true;
    }
    if !s.ports.trim().is_empty() && ports::parse(&s.ports).is_none() {
        ui.label(RichText::new(t.tk_bad_ports).color(colors.warning));
    }
    let host = s.host();
    s.keep_leave();
    if toolkit::valid_host(&host) && !toolkit::is_loopback(&host) {
        let color = if s.allowed {
            colors.text
        } else {
            colors.warning
        };
        ui.checkbox(&mut s.allowed, RichText::new(t.sl_allowed).color(color));
        s.keep_leave();
    }
    if s.tried.1 == 0 {
        return;
    }
    ui.add_space(6.0);
    ui.label(
        RichText::new(fill(t.tk_open_ports, &[&s.open_ports.len(), &s.tried.0]))
            .strong()
            .color(colors.text),
    );
    ScrollArea::vertical()
        .id_salt("vyron-toolkit-ports")
        .auto_shrink([false, true])
        .show(ui, |ui| {
            egui::Grid::new("vyron-toolkit-ports-grid")
                .striped(true)
                .num_columns(3)
                .show(ui, |ui| {
                    for o in &s.open_ports {
                        ui.label(
                            RichText::new(format!("{}/tcp", o.port))
                                .monospace()
                                .strong(),
                        );
                        ui.label(o.service);
                        ui.label(
                            RichText::new(o.banner.as_deref().unwrap_or(""))
                                .monospace()
                                .size(11.0)
                                .color(colors.text_muted),
                        );
                        ui.end_row();
                    }
                });
            if s.open_ports.is_empty() && !s.scanning() {
                ui.label(RichText::new(t.tk_no_open).color(colors.success));
            }
            ui.add_space(6.0);
            findings_list(ui, &s.findings(), t, colors);
            ai_row(
                ui,
                s,
                !s.open_ports.is_empty() && !s.scanning(),
                t,
                colors,
                asked,
            );
        });
}

fn tls_tab(
    ui: &mut Ui,
    s: &mut ToolkitState,
    t: &'static Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    intro(ui, t.tk_tls_intro, colors);
    let running = s.tls_job.is_some();
    let go = target_row(ui, s, t, colors, t.tk_server_hint, |ui, s| {
        if running {
            vyron_panel::spinner::spinner(ui);
            false
        } else {
            ui.add_enabled(
                toolkit::valid_host(&s.host()),
                egui::Button::new(format!("{}  {}", vyron_panel::icons::SHIELD, t.tk_check)),
            )
            .clicked()
        }
    });
    if go && !running {
        asked.tls = true;
    }
    let Some(result) = &s.tls else { return };
    ScrollArea::vertical()
        .id_salt("vyron-toolkit-tls")
        .auto_shrink([false, true])
        .show(ui, |ui| {
            match result {
                Err(e) => {
                    ui.label(RichText::new(failure_text(t, e)).color(colors.error));
                }
                Ok(r) => {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(t.tk_protocol).strong());
                        ui.label(
                            RichText::new(format!("{} · {}", r.protocol, r.cipher)).monospace(),
                        );
                    });
                    ui.horizontal_wrapped(|ui| {
                        for (v, a) in &r.versions {
                            let (text, color) = match (a, *v) {
                                (Some(true), "TLS 1.0" | "TLS 1.1") => {
                                    (t.tk_accepted, colors.error)
                                }
                                (Some(true), _) => (t.tk_accepted, colors.success),
                                (Some(false), "TLS 1.3") => (t.tk_refused, colors.warning),
                                (Some(false), _) => (t.tk_refused, colors.text_muted),
                                (None, _) => ("?", colors.text_muted),
                            };
                            chip(ui, &format!("{v}: {text}"), color, colors);
                        }
                    });
                    ui.add_space(4.0);
                    ui.label(RichText::new(t.tk_chain).strong());
                    for (i, c) in r.chain.iter().enumerate() {
                        Frame::new()
                            .fill(mix(colors.background, colors.accent, 0.04))
                            .corner_radius(6)
                            .inner_margin(Margin::symmetric(10, 6))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(
                                    RichText::new(format!("{}. {}", i + 1, c.subject)).strong(),
                                );
                                ui.label(
                                    RichText::new(fill(t.tk_issued_by, &[&c.issuer]))
                                        .color(colors.text_muted),
                                );
                                let until = jiff::Timestamp::from_second(c.not_after)
                                    .map(|ts| ts.strftime("%Y-%m-%d").to_string())
                                    .unwrap_or_default();
                                ui.label(
                                    RichText::new(format!(
                                        "{} {until} · {} {} · {}",
                                        t.tk_valid_until, c.key, c.bits, c.signature
                                    ))
                                    .monospace()
                                    .size(11.0),
                                );
                                if !c.names.is_empty() {
                                    let shown: Vec<&str> =
                                        c.names.iter().take(12).map(String::as_str).collect();
                                    let more = c.names.len().saturating_sub(12);
                                    let text = if more > 0 {
                                        format!("{} (+{more})", shown.join(", "))
                                    } else {
                                        shown.join(", ")
                                    };
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(text).size(11.0).color(colors.text_muted),
                                        )
                                        .wrap(),
                                    );
                                }
                                ui.label(
                                    RichText::new(&c.sha256)
                                        .monospace()
                                        .size(10.0)
                                        .color(colors.text_muted),
                                );
                            });
                        ui.add_space(3.0);
                    }
                    ui.add_space(6.0);
                    findings_list(ui, &s.findings(), t, colors);
                }
            }
            ai_row(ui, s, result.is_ok(), t, colors, asked);
        });
}

fn dns_tab(
    ui: &mut Ui,
    s: &mut ToolkitState,
    t: &'static Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    intro(ui, t.tk_dns_intro, colors);
    let running = s.dns_job.is_some();
    let go = target_row(ui, s, t, colors, t.tk_domain_hint, |ui, s| {
        if running {
            vyron_panel::spinner::spinner(ui);
            false
        } else {
            domain_button(ui, &s.host(), t.tk_check, t, colors)
        }
    });
    if go && !running {
        asked.dns = true;
    }
    let Some(result) = &s.dns else { return };
    ScrollArea::vertical()
        .id_salt("vyron-toolkit-dns")
        .auto_shrink([false, true])
        .show(ui, |ui| {
            match result {
                Err(e) => {
                    ui.label(RichText::new(failure_text(t, e)).color(colors.error));
                }
                Ok(d) => {
                    egui::Grid::new("vyron-toolkit-dns-grid")
                        .striped(true)
                        .num_columns(2)
                        .show(ui, |ui| {
                            let dkim: Vec<String> = d
                                .dkim
                                .iter()
                                .map(|(s, _)| format!("{s}._domainkey"))
                                .collect();
                            let mta: Vec<String> = d.mta_sts.iter().cloned().collect();
                            let rpt: Vec<String> = d.tls_rpt.iter().cloned().collect();
                            for (k, v) in [
                                ("A", &d.a),
                                ("AAAA", &d.aaaa),
                                ("NS", &d.ns),
                                ("MX", &d.mx),
                                ("SPF", &d.spf),
                                ("DMARC", &d.dmarc),
                                ("DKIM", &dkim),
                                ("CAA", &d.caa),
                                ("MTA-STS", &mta),
                                ("TLS-RPT", &rpt),
                            ] {
                                ui.label(RichText::new(k).strong());
                                if v.is_empty() {
                                    ui.label(RichText::new("—").color(colors.text_muted));
                                } else {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(v.join("\n")).monospace().size(11.0),
                                        )
                                        .wrap(),
                                    );
                                }
                                ui.end_row();
                            }
                        });
                    ui.add_space(6.0);
                    findings_list(ui, &s.findings(), t, colors);
                }
            }
            ai_row(ui, s, result.is_ok(), t, colors, asked);
        });
}

fn names_tab(
    ui: &mut Ui,
    s: &mut ToolkitState,
    t: &'static Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    intro(ui, t.tk_names_intro, colors);
    let running = s.names_job.is_some();
    let go = target_row(ui, s, t, colors, t.tk_domain_hint, |ui, s| {
        if running {
            vyron_panel::spinner::spinner(ui);
            ui.label(RichText::new(t.tk_searching).color(colors.text_muted));
            false
        } else {
            domain_button(ui, &s.host(), t.tk_find, t, colors)
        }
    });
    if go && !running {
        asked.names = true;
    }
    let Some(result) = &s.names else { return };
    match result {
        Err(e) => {
            ui.label(RichText::new(failure_text(t, e)).color(colors.error));
        }
        Ok(names) => {
            let live = names.iter().filter(|(_, ips)| !ips.is_empty()).count();
            ui.label(RichText::new(fill(t.tk_found_names, &[&names.len(), &live])).strong());
            ScrollArea::vertical()
                .id_salt("vyron-toolkit-names")
                .max_height(ui.available_height() - 120.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    egui::Grid::new("vyron-toolkit-names-grid")
                        .striped(true)
                        .num_columns(3)
                        .show(ui, |ui| {
                            for (name, ips) in names {
                                ui.label(RichText::new(name).monospace());
                                if ips.is_empty() {
                                    chip(ui, t.tk_gone, colors.text_muted, colors);
                                } else {
                                    chip(ui, t.tk_live, colors.success, colors);
                                }
                                let ips: Vec<String> =
                                    ips.iter().take(3).map(|i| i.to_string()).collect();
                                ui.label(
                                    RichText::new(ips.join(", "))
                                        .monospace()
                                        .size(11.0)
                                        .color(colors.text_muted),
                                );
                                ui.end_row();
                            }
                        });
                });
        }
    }
    ai_row(
        ui,
        s,
        matches!(result, Ok(n) if !n.is_empty()),
        t,
        colors,
        asked,
    );
}

fn passwords_tab(
    ui: &mut Ui,
    s: &mut ToolkitState,
    t: &'static Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    intro(ui, t.tk_pw_intro, colors);
    ui.horizontal(|ui| {
        let r = ui.add(
            egui::TextEdit::singleline(&mut s.password)
                .id(Id::unique(PASSWORD_FIELD))
                .password(!s.reveal)
                .hint_text(t.tk_pw_hint)
                .desired_width(340.0),
        );
        if std::mem::take(&mut s.focus) {
            r.request_focus();
        }
        ui.checkbox(&mut s.reveal, t.tk_show);
        let running = s.pwned_job.is_some();
        if running {
            vyron_panel::spinner::spinner(ui);
        } else if ui
            .add_enabled(
                !s.password.is_empty(),
                egui::Button::new(format!(
                    "{}  {}",
                    vyron_panel::icons::SHIELD,
                    t.tk_pwned_check
                )),
            )
            .on_hover_text(t.tk_pwned_privacy)
            .clicked()
        {
            asked.pwned = true;
        }
    });
    if !s.password.is_empty() {
        let st = passwords::strength(&s.password);
        let color = match st.score {
            0 => colors.error,
            1 => mix(colors.error, colors.warning, 0.5),
            2 => colors.warning,
            3 => mix(colors.warning, colors.success, 0.6),
            _ => colors.success,
        };
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(220.0, 8.0), egui::Sense::hover());
            ui.painter()
                .rect_filled(rect, 4.0, mix(colors.background, colors.text_muted, 0.2));
            let mut done = rect;
            done.set_width(rect.width() * (f32::from(st.score) + 1.0) / 5.0);
            ui.painter().rect_filled(done, 4.0, color);
            ui.label(RichText::new(score_text(t, st.score)).strong().color(color));
            ui.label(
                RichText::new(fill(t.tk_bits, &[&(st.bits.round() as u64)]))
                    .color(colors.text_muted),
            );
        });
        ui.label(fill(t.tk_offline, &[&duration_text(t, st.offline)]));
        ui.label(fill(t.tk_online, &[&duration_text(t, st.online)]));
        for w in &st.warnings {
            ui.label(RichText::new(format!("• {}", warning_text(t, w))).color(colors.warning));
        }
        let key = passwords::sha1_hex(&s.password);
        if let Some((for_key, result)) = &s.pwned
            && *for_key == key
        {
            match result {
                Ok(0) => {
                    ui.label(RichText::new(t.tk_not_pwned).strong().color(colors.success));
                }
                Ok(n) => {
                    ui.label(
                        RichText::new(fill(t.tk_pwned, &[n]))
                            .strong()
                            .color(colors.error),
                    );
                }
                Err(e) => {
                    ui.label(RichText::new(failure_text(t, e)).color(colors.error));
                }
            }
        }
    }
    ui.add_space(12.0);
    ui.label(RichText::new(t.tk_generate_title).strong());
    ui.horizontal(|ui| {
        let l = ui.label(t.tk_length);
        ui.add(egui::DragValue::new(&mut s.length).range(8..=128))
            .labelled_by(l.id);
        ui.checkbox(&mut s.symbols, t.tk_symbols);
        if ui.button(t.tk_generate).clicked() {
            s.generated = passwords::generate(s.length, s.symbols);
        }
        if ui.button(t.tk_passphrase).clicked() {
            s.generated = passwords::passphrase(5);
        }
    });
    if !s.generated.is_empty() {
        ui.horizontal(|ui| {
            ui.label(RichText::new(&s.generated).monospace().size(14.0).strong());
            if ui
                .button(vyron_panel::icons::COPY)
                .on_hover_text(t.tk_copy)
                .clicked()
            {
                asked.copy = Some(s.generated.clone());
            }
            if ui.button(t.tk_measure).clicked() {
                s.password = s.generated.clone();
            }
        });
    }
}

fn hashes_tab(
    ui: &mut Ui,
    s: &mut ToolkitState,
    t: &'static Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    intro(ui, t.tk_hash_intro, colors);
    let r = ui.add(
        egui::TextEdit::singleline(&mut s.hash)
            .hint_text(t.tk_hash_hint)
            .font(egui::TextStyle::Monospace)
            .desired_width(f32::INFINITY),
    );
    if std::mem::take(&mut s.focus) {
        r.request_focus();
    }
    if !s.hash.trim().is_empty() {
        let guesses = hashes::identify(&s.hash);
        if guesses.is_empty() {
            ui.label(RichText::new(t.tk_hash_unknown).color(colors.text_muted));
        }
        ui.horizontal_wrapped(|ui| {
            for g in &guesses {
                let color = if g.for_passwords {
                    colors.success
                } else {
                    colors.warning
                };
                chip(ui, g.name, color, colors);
            }
        });
        if let Some(g) = guesses.first() {
            let text = if g.name == "JWT" {
                t.tk_hash_jwt
            } else if g.for_passwords {
                t.tk_hash_strong
            } else if g.salted {
                t.tk_hash_salted
            } else {
                t.tk_hash_weak
            };
            ui.add(egui::Label::new(RichText::new(text).size(12.0)).wrap());
        }
    }
    ui.add_space(12.0);
    ui.label(RichText::new(t.tk_sums_title).strong());
    ui.horizontal(|ui| {
        if ui
            .button(format!(
                "{}  {}",
                vyron_panel::icons::FOLDER,
                t.tk_choose_file
            ))
            .clicked()
        {
            asked.file = true;
        }
        let r = ui.add(
            egui::TextEdit::singleline(&mut s.sum_text)
                .hint_text(t.tk_sum_text_hint)
                .desired_width(320.0),
        );
        if r.changed() {
            if let Some(reading) = s.file_job.take() {
                reading.stop();
            }
            s.clear_sums();
            s.sums = (!s.sum_text.is_empty()).then(|| hashes::sums(s.sum_text.as_bytes()));
        }
    });
    ui.add(
        egui::TextEdit::singleline(&mut s.expected)
            .hint_text(t.tk_expected_hint)
            .font(egui::TextStyle::Monospace)
            .desired_width(f32::INFINITY),
    );
    if let Some(reading) = &s.file_job {
        reading.draw(ui, t);
    }
    let of_file = s.file.as_ref();
    if let Some(sums) = of_file.map(|file| &file.sums).or(s.sums.as_ref()) {
        if let Some(file) = of_file {
            ui.label(RichText::new(&file.name).strong());
        }
        egui::Grid::new("vyron-toolkit-sums")
            .num_columns(3)
            .show(ui, |ui| {
                for (k, v) in [
                    ("MD5", &sums.md5),
                    ("SHA-1", &sums.sha1),
                    ("SHA-256", &sums.sha256),
                    ("SHA-512", &sums.sha512),
                ] {
                    ui.label(RichText::new(k).strong());
                    if ui
                        .small_button(vyron_panel::icons::COPY)
                        .on_hover_text(t.tk_copy)
                        .clicked()
                    {
                        asked.copy = Some(v.clone());
                    }
                    // Last: only the last column has the width left.
                    ui.add(egui::Label::new(RichText::new(v).monospace().size(11.0)).truncate());
                    ui.end_row();
                }
            });
        if !s.expected.trim().is_empty() {
            match hashes::matches(sums, &s.expected) {
                Some(which) => {
                    ui.label(
                        RichText::new(fill(t.tk_match, &[&which]))
                            .strong()
                            .color(colors.success),
                    );
                }
                None => {
                    ui.label(RichText::new(t.tk_no_match).strong().color(colors.error));
                }
            }
        }
        if let Some(file) = of_file {
            download::draw(ui, file, t, colors);
        }
    }
}

/// A pasted text, in a box that grows with it.
fn paste_box(ui: &mut Ui, id: &str, text: &mut String, hint: &str, focus: bool) -> bool {
    let r = ScrollArea::vertical()
        .id_salt(hint)
        .max_height(170.0)
        .show(ui, |ui| {
            ui.add(
                egui::TextEdit::multiline(text)
                    .id(Id::unique(id))
                    .hint_text(hint)
                    .font(egui::TextStyle::Monospace)
                    .desired_rows(6)
                    .desired_width(f32::INFINITY),
            )
        })
        .inner;
    if focus {
        r.request_focus();
    }
    r.changed()
}

fn mail_tab(
    ui: &mut Ui,
    s: &mut ToolkitState,
    t: &'static Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    intro(ui, t.tk_mail_intro, colors);
    let focus = std::mem::take(&mut s.focus);
    if paste_box(
        ui,
        "vyron-toolkit-mail-text",
        &mut s.mail,
        t.tk_mail_hint,
        focus,
    ) {
        s.headers = mail::parse(&s.mail);
        s.ai = None;
    }
    if s.mail.trim().is_empty() {
        return;
    }
    let Some(h) = &s.headers else {
        ui.label(RichText::new(t.tk_mail_none).color(colors.warning));
        return;
    };
    ui.add_space(6.0);
    ScrollArea::vertical()
        .id_salt("vyron-toolkit-mail")
        .auto_shrink([false, true])
        .show(ui, |ui| {
            egui::Grid::new("vyron-toolkit-mail-grid")
                .num_columns(2)
                .spacing([12.0, 3.0])
                .show(ui, |ui| {
                    let from = if h.from_name.is_empty() {
                        h.from.clone()
                    } else {
                        format!("{} <{}>", h.from_name, h.from)
                    };
                    for (k, v) in [
                        (t.tk_mail_from, Some(from)),
                        (t.tk_mail_reply, h.reply_to.clone()),
                        (t.tk_mail_bounce, h.return_path.clone()),
                        (t.tk_mail_subject, Some(h.subject.clone())),
                        (
                            t.tk_mail_signed,
                            (!h.signed_by.is_empty()).then(|| h.signed_by.join(", ")),
                        ),
                    ] {
                        if let Some(v) = v {
                            ui.label(RichText::new(k).strong());
                            ui.add(egui::Label::new(RichText::new(v).monospace()).truncate());
                            ui.end_row();
                        }
                    }
                });
            ui.horizontal_wrapped(|ui| {
                for (k, v) in [("SPF", &h.spf), ("DKIM", &h.dkim), ("DMARC", &h.dmarc)] {
                    let (text, color) = match v.as_deref() {
                        Some("pass") => ("pass", colors.success),
                        Some(r @ ("fail" | "softfail" | "permerror")) => (r, colors.error),
                        Some(r) => (r, colors.warning),
                        None => ("?", colors.text_muted),
                    };
                    chip(ui, &format!("{k}: {text}"), color, colors);
                }
            });
            if !h.hops.is_empty() {
                ui.add_space(6.0);
                ui.label(RichText::new(t.tk_mail_route).strong());
                for (i, hop) in h.hops.iter().enumerate() {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(format!("{}.", i + 1)).color(colors.text_muted));
                        ui.label(RichText::new(&hop.from).monospace());
                        if let Some(ip) = &hop.ip {
                            ui.label(
                                RichText::new(format!("[{ip}]"))
                                    .monospace()
                                    .color(colors.text_muted),
                            );
                        }
                        ui.label("→");
                        ui.label(RichText::new(&hop.by).monospace());
                        if let Some(d) = hop.delay {
                            let color = if d > 3600 {
                                colors.warning
                            } else {
                                colors.text_muted
                            };
                            ui.label(RichText::new(format!("+{d} s")).color(color));
                        }
                    });
                }
            }
            ui.add_space(6.0);
            findings_list(ui, &s.findings(), t, colors);
            ai_row(ui, s, true, t, colors, asked);
        });
}

fn keys_tab(
    ui: &mut Ui,
    s: &mut ToolkitState,
    t: &'static Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    intro(ui, t.tk_keys_intro, colors);
    if ui
        .button(format!(
            "{}  {}",
            vyron_panel::icons::FOLDER,
            t.tk_choose_file
        ))
        .clicked()
    {
        asked.keys_file = true;
    }
    let focus = std::mem::take(&mut s.focus);
    if paste_box(ui, KEYS_FIELD, &mut s.keys, t.tk_keys_hint, focus) {
        s.key_items = keys::parse(&s.keys);
        s.ai = None;
    }
    if s.keys.trim().is_empty() {
        return;
    }
    if s.key_items.is_empty() {
        ui.label(RichText::new(t.tk_keys_none).color(colors.warning));
        return;
    }
    ui.add_space(6.0);
    ScrollArea::vertical()
        .id_salt("vyron-toolkit-keys")
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for item in &s.key_items {
                Frame::new()
                    .fill(mix(colors.background, colors.accent, 0.04))
                    .corner_radius(6)
                    .inner_margin(Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!(
                                    "#{} {}",
                                    item.index,
                                    key_summary(t, &item.kind)
                                ))
                                .strong(),
                            )
                            .wrap(),
                        );
                        if let keys::Kind::Certificate(c) = &item.kind {
                            if !c.names.is_empty() {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(format!(
                                            "{}: {}",
                                            t.tk_keys_names,
                                            c.names.join(", ")
                                        ))
                                        .size(11.0)
                                        .color(colors.text_muted),
                                    )
                                    .wrap(),
                                );
                            }
                            ui.label(
                                RichText::new(fill(t.tk_issued_by, &[&c.issuer]))
                                    .size(11.0)
                                    .color(colors.text_muted),
                            );
                            ui.label(
                                RichText::new(&c.sha256)
                                    .monospace()
                                    .size(10.0)
                                    .color(colors.text_muted),
                            );
                        }
                    });
                ui.add_space(3.0);
            }
            ui.add_space(6.0);
            findings_list(ui, &s.findings(), t, colors);
            ai_row(ui, s, true, t, colors, asked);
        });
}

fn traces_tab(
    ui: &mut Ui,
    s: &mut ToolkitState,
    t: &'static Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    intro(ui, t.tk_traces_intro, colors);
    let reading = s.traces_job.is_some();
    ui.horizontal(|ui| {
        if ui
            .add_enabled(
                !reading,
                egui::Button::new(format!(
                    "{}  {}",
                    vyron_panel::icons::FOLDER,
                    t.tk_traces_open
                )),
            )
            .clicked()
        {
            asked.traces_file = true;
        }
        if reading {
            vyron_panel::spinner::spinner(ui);
            ui.label(RichText::new(t.tk_traces_reading).color(colors.text_muted));
        }
    });
    let focus = std::mem::take(&mut s.focus);
    if paste_box(
        ui,
        "vyron-toolkit-traces-text",
        &mut s.traces,
        t.tk_traces_hint,
        focus,
    ) {
        s.ai = None;
        s.traces_report =
            (!s.traces.trim().is_empty()).then(|| (String::new(), traces::analyse(&s.traces)));
    }
    let Some((name, r)) = &s.traces_report else {
        return;
    };
    if r.auth_lines + r.web_lines == 0 {
        ui.label(RichText::new(t.tk_traces_none).color(colors.warning));
        return;
    }
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        if !name.is_empty() {
            ui.label(RichText::new(name).strong());
        }
        ui.label(
            RichText::new(fill(
                t.tk_traces_read,
                &[&r.lines, &r.auth_lines, &r.web_lines],
            ))
            .color(colors.text_muted),
        );
    });
    ScrollArea::vertical()
        .id_salt("vyron-toolkit-traces")
        .auto_shrink([false, true])
        .show(ui, |ui| {
            findings_list(ui, &s.findings(), t, colors);
            if !r.sources.is_empty() {
                ui.add_space(6.0);
                ui.label(RichText::new(t.tk_traces_sources).strong());
                egui::Grid::new("vyron-toolkit-traces-grid")
                    .num_columns(6)
                    .striped(true)
                    .spacing([14.0, 3.0])
                    .show(ui, |ui| {
                        for head in [
                            t.tk_traces_ip,
                            t.tk_traces_failures,
                            t.tk_traces_users,
                            t.tk_traces_probes,
                            t.tk_traces_attacks,
                            t.tk_traces_last,
                        ] {
                            ui.label(RichText::new(head).strong().size(11.0));
                        }
                        ui.end_row();
                        for src in r.sources.iter().take(50) {
                            let worry = match src.worry() {
                                Level::Bad => colors.error,
                                Level::Warn => colors.warning,
                                _ => colors.text,
                            };
                            let ip = ui.label(RichText::new(&src.ip).monospace().color(worry));
                            if let Some(tool) = &src.scanner {
                                ip.on_hover_text(tool);
                            }
                            ui.label(src.failures.to_string());
                            let users: Vec<&str> =
                                src.users.iter().take(4).map(String::as_str).collect();
                            let more = src.users.len().saturating_sub(4);
                            let users = if more > 0 {
                                format!("{} (+{more})", users.join(", "))
                            } else {
                                users.join(", ")
                            };
                            ui.add(egui::Label::new(RichText::new(users).size(11.0)).truncate());
                            let probes = ui.label(src.probes.to_string());
                            if !src.paths.is_empty() {
                                probes.on_hover_text(src.paths.join("\n"));
                            }
                            let attacks: Vec<&str> = src.attacks.iter().map(|a| a.name()).collect();
                            ui.label(RichText::new(attacks.join(", ")).size(11.0));
                            ui.label(RichText::new(&src.last).size(11.0).color(colors.text_muted));
                            ui.end_row();
                        }
                    });
                ui.add_space(8.0);
                ui.label(RichText::new(t.tk_traces_rules).strong());
                ui.add(
                    egui::Label::new(
                        RichText::new(t.tk_traces_rules_hint)
                            .size(12.0)
                            .color(colors.text_muted),
                    )
                    .wrap(),
                );
                ui.horizontal(|ui| {
                    if ui
                        .button(format!(
                            "{}  {}",
                            vyron_panel::icons::COPY,
                            t.tk_traces_copy
                        ))
                        .clicked()
                    {
                        asked.copy = Some(traces::block_rules(r));
                    }
                    if ui.button(t.tk_traces_to_editor).clicked() {
                        asked.rules = true;
                    }
                });
            }
            ai_row(ui, s, true, t, colors, asked);
        });
}

#[cfg(test)]
mod tests;
