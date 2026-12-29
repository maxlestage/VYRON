//! What each tool of the Security Toolkit computes from what it is given:
//! the findings of each tab, the report sent to the model and the editor,
//! and the words shown.

use super::*;
use crate::stage::{Folder, Stage};
use std::io::{Read, Write};
use std::net::TcpListener;
use vyron_core::Locale;
use vyron_panel::fake::Fake;

const LOCALES: [Locale; 3] = [Locale::Fr, Locale::En, Locale::Es];

fn en() -> &'static Strings {
    Locale::En.strings()
}

/// Every finding has a title in every language, and advice unless it is
/// good news.
fn worded(findings: &[Finding]) {
    assert!(!findings.is_empty());
    for f in findings {
        for locale in LOCALES {
            let (title, advice) = texts(locale.strings(), f.id);
            assert!(!title.is_empty(), "{} has no title in {locale:?}", f.id);
            if f.level != Level::Good {
                assert!(!advice.is_empty(), "{} has no advice in {locale:?}", f.id);
            }
        }
    }
}

fn ids(findings: &[Finding]) -> Vec<&'static str> {
    findings.iter().map(|f| f.id).collect()
}

#[test]
fn ports_are_tried_on_this_computer_or_with_leave() {
    let mut s = ToolkitState {
        target: "localhost".into(),
        ..Default::default()
    };
    assert!(s.may_scan(), "this computer");
    s.target = "http://nora.example.com:8080/admin".into();
    assert_eq!(s.host(), "nora.example.com");
    assert!(!s.may_scan(), "a machine elsewhere, without leave");
    s.allowed = true;
    assert!(s.may_scan(), "the user says they may test it");
    s.ports = "not ports".into();
    assert!(!s.may_scan(), "ports that cannot be read");
    s.ports = "top".into();
    s.target = "not a host!".into();
    assert!(!s.may_scan());
}

/// « This site is mine » is said of one machine: not of the next one typed.
#[test]
fn the_leave_is_for_one_machine() {
    let mut s = ToolkitState {
        target: "nora.example.com".into(),
        ..Default::default()
    };
    s.allowed = true;
    s.keep_leave();
    s.target = "https://nora.example.com/admin".into();
    s.keep_leave();
    assert!(s.may_scan(), "the same machine");
    s.target = "shop.example.com".into();
    assert!(!s.may_scan(), "another one, at once");
    s.keep_leave();
    assert!(!s.allowed, "and the box is no longer ticked");
    s.target = "nora.example.com".into();
    assert!(!s.may_scan(), "it is asked again");
}

#[test]
fn open_ports_are_worded_and_reported() {
    let open = |port, service, banner: Option<&str>| ports::Open {
        port,
        service,
        banner: banner.map(str::to_owned),
    };
    let mut s = ToolkitState {
        target: "203.0.113.5".into(),
        allowed: true,
        open_ports: vec![
            open(23, "telnet", None),
            open(22, "ssh", Some("SSH-2.0-OpenSSH_9.6 `x`")),
        ],
        ..Default::default()
    };
    let found = s.findings();
    assert!(ids(&found).contains(&"p_telnet"), "{:?}", ids(&found));
    assert!(
        found.windows(2).all(|w| w[0].level <= w[1].level),
        "the worst first"
    );
    worded(&found);
    let report = report(&s, en());
    assert!(report.starts_with("# Ports — 203.0.113.5"), "{report}");
    assert!(report.contains("- 23/tcp telnet"));
    // A banner cannot close the code around it.
    assert!(report.contains("`SSH-2.0-OpenSSH_9.6 'x'`"), "{report}");
    assert!(report.contains(texts(en(), "p_telnet").0));
    // The same port on this computer only: less to worry about.
    s.target = "127.0.0.1".into();
    assert!(s.findings().len() <= found.len());
}

fn certificate() -> tls::Cert {
    tls::parse_cert(include_bytes!("toolkit/test_cert.der")).unwrap()
}

#[test]
fn the_tls_of_a_server_is_reported() {
    let s = ToolkitState {
        tab: Tab::Tls,
        target: "vyron.test:8443".into(),
        tls: Some(Ok(tls::Report {
            host: "vyron.test".into(),
            port: 8443,
            protocol: "TLSv1_2".into(),
            cipher: "TLS13_AES_128_GCM_SHA256".into(),
            untrusted: Some("self-signed".into()),
            chain: vec![certificate()],
            versions: vec![("TLS 1.0", Some(true)), ("TLS 1.3", Some(false))],
        })),
        ..Default::default()
    };
    let found = s.findings();
    let found_ids = ids(&found);
    for id in ["tls_untrusted", "tls_old_versions", "tls_no_13"] {
        assert!(found_ids.contains(&id), "{id} in {found_ids:?}");
    }
    worded(&found);
    let report = report(&s, en());
    assert!(
        report.contains("TLSv1_2 · TLS13_AES_128_GCM_SHA256"),
        "{report}"
    );
    assert!(
        report.contains("- TLS 1.0: accepted\n- TLS 1.3: refused"),
        "{report}"
    );
    assert!(
        report.contains("- CN=vyron.test ← CN=vyron.test (EC 256, ECDSA with SHA-256)"),
        "{report}"
    );
    // Not asked yet, or failed: nothing found.
    let failed = ToolkitState {
        tab: Tab::Tls,
        tls: Some(Err("refused".into())),
        ..Default::default()
    };
    assert!(failed.findings().is_empty());
}

#[test]
fn the_dns_and_mail_of_a_domain_are_reported() {
    let s = ToolkitState {
        tab: Tab::Dns,
        target: "example.com".into(),
        dns: Some(Ok(dns::Domain {
            name: "example.com".into(),
            spf: vec!["v=spf1 +all".into()],
            ns: vec!["ns1.example.com".into()],
            ..Default::default()
        })),
        ..Default::default()
    };
    let found = s.findings();
    let found_ids = ids(&found);
    for id in ["dns_no_mx", "spf_open", "dmarc_missing", "dnssec_off"] {
        assert!(found_ids.contains(&id), "{id} in {found_ids:?}");
    }
    worded(&found);
    let report = report(&s, en());
    assert!(report.contains("- SPF: `v=spf1 +all`"), "{report}");
    assert!(report.contains("- NS: `ns1.example.com`"), "{report}");
    assert!(report.contains("- DNSSEC: false"), "{report}");
}

#[test]
fn the_names_under_a_domain_are_reported_three_hundred_at_most() {
    let names: Names = (0..400)
        .map(|i| {
            (
                format!("n{i}.example.com"),
                vec!["192.0.2.1".parse().unwrap()],
            )
        })
        .collect();
    let s = ToolkitState {
        tab: Tab::Subdomains,
        target: "example.com".into(),
        names: Some(Ok(names)),
        ..Default::default()
    };
    let report = report(&s, en());
    assert!(report.contains("- n0.example.com 192.0.2.1\n"), "{report}");
    assert_eq!(report.matches(".example.com 192.0.2.1").count(), 300);
}

#[test]
fn a_password_and_what_is_hashed_never_go_in_a_report() {
    let secret = "Nora-Petit-2026!";
    let mut s = ToolkitState {
        password: secret.into(),
        generated: "kept-out-too".into(),
        hash: "5baa61e4c9b93f3f0682250b6cf8331b7ee68fd8".into(),
        sum_text: "the text summed".into(),
        ..Default::default()
    };
    for tab in [
        Tab::Passwords,
        Tab::Hashes,
        Tab::Ports,
        Tab::Mail,
        Tab::Keys,
    ] {
        s.tab = tab;
        let report = report(&s, en());
        for kept in [secret, "kept-out-too", "the text summed"] {
            assert!(!report.contains(kept), "{tab:?}: {report}");
        }
    }
}

#[test]
fn what_weakens_a_password_and_how_long_it_holds_are_worded() {
    for pw in [
        "abc",
        "password1",
        "123456789",
        "aaaaaaaa",
        "Nora1987",
        "19870412",
    ] {
        for w in passwords::strength(pw).warnings {
            for locale in LOCALES {
                assert!(
                    !warning_text(locale.strings(), w).is_empty(),
                    "{w} {locale:?}"
                );
            }
        }
    }
    for locale in LOCALES {
        for score in 0..=4 {
            assert!(!score_text(locale.strings(), score).is_empty());
        }
    }
    let t = en();
    assert_eq!(duration_text(t, 0.2), t.tk_instant);
    assert_eq!(duration_text(t, 42.0), fill(t.tk_seconds, &[&42]));
    assert_eq!(duration_text(t, 90.0), fill(t.tk_minutes, &[&2]));
    assert_eq!(duration_text(t, 3.0 * 3600.0), fill(t.tk_hours, &[&3]));
    assert_eq!(duration_text(t, 5.0 * 86_400.0), fill(t.tk_days, &[&5]));
    assert_eq!(
        duration_text(t, 31_557_600.0 * 12.0),
        fill(t.tk_years, &[&12])
    );
    assert_eq!(duration_text(t, 1e30), t.tk_centuries);
}

#[test]
fn the_headers_of_an_e_mail_are_reported() {
    let text = "Return-Path: <bounce@mailer.example.net>\n\
Received: from mx.example.org (mx.example.org [192.0.2.10]) by mail.example.com; Mon, 07 Dec 2026 10:00:05 +0000\n\
Authentication-Results: mail.example.com; spf=fail smtp.mailfrom=example.net; dkim=none; dmarc=fail\n\
From: \"Nora Petit\" <nora@example.com>\n\
Reply-To: nora.petit@other.example\n\
Subject: Votre facture\n\
Date: Mon, 07 Dec 2026 10:00:00 +0000\n";
    let s = ToolkitState {
        tab: Tab::Mail,
        headers: mail::parse(text),
        ..Default::default()
    };
    let found = s.findings();
    let found_ids = ids(&found);
    for id in ["mail_spf_fail", "mail_dmarc_fail", "mail_reply_to"] {
        assert!(found_ids.contains(&id), "{id} in {found_ids:?}");
    }
    worded(&found);
    let report = report(&s, en());
    for line in [
        "Nora Petit <nora@example.com>",
        "nora.petit@other.example",
        "bounce@mailer.example.net",
        "Votre facture",
        "- SPF: fail",
        "- DKIM: none",
    ] {
        assert!(report.contains(line), "{line} in {report}");
    }
    assert!(
        report.contains("1. mx.example.org [192.0.2.10] → mail.example.com"),
        "{report}"
    );
}

/// The test certificate, as it is pasted.
fn pem() -> String {
    const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let der = include_bytes!("toolkit/test_cert.der");
    let mut b64 = String::new();
    for chunk in der.chunks(3) {
        let n = chunk.iter().fold(0u32, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - chunk.len()));
        for i in 0..4 {
            if i <= chunk.len() {
                b64.push(ABC[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                b64.push('=');
            }
        }
    }
    let lines: Vec<&str> = b64
        .as_bytes()
        .chunks(64)
        .map(|l| std::str::from_utf8(l).unwrap())
        .collect();
    format!(
        "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n",
        lines.join("\n")
    )
}

#[test]
fn keys_are_reported_by_what_they_are_never_by_what_they_hold() {
    let pasted = pem();
    let s = ToolkitState {
        tab: Tab::Keys,
        key_items: keys::parse(&pasted),
        keys: pasted.clone(),
        ..Default::default()
    };
    assert_eq!(s.key_items.len(), 1);
    let report = report(&s, en());
    let summary = key_summary(en(), &s.key_items[0].kind);
    assert!(summary.starts_with(en().tk_keys_certificate), "{summary}");
    assert!(summary.contains("vyron.test"), "{summary}");
    assert!(summary.contains("2036-12-04"), "{summary}");
    assert!(report.contains(&format!("- #1 {summary}")), "{report}");
    let body = pasted.lines().nth(1).unwrap();
    assert!(!report.contains(body), "the content of the block");
    // The other kinds, in a line.
    for (kind, word) in [
        (keys::Kind::Request, en().tk_keys_request),
        (
            keys::Kind::PublicKey("RSA".into(), 2048),
            en().tk_keys_public,
        ),
        (
            keys::Kind::Other("DH PARAMETERS".into()),
            en().tk_keys_other,
        ),
    ] {
        assert!(key_summary(en(), &kind).starts_with(word));
    }
}

#[test]
fn the_traces_of_attacks_in_a_log_are_reported() {
    let mut log = String::new();
    for (i, user) in ["root", "admin", "nora", "test", "oracle", "git"]
        .iter()
        .enumerate()
    {
        log.push_str(&format!(
            "Dec  7 10:00:0{i} host sshd[42]: Failed password for invalid user {user} from 203.0.113.50 port 5{i}000 ssh2\n"
        ));
    }
    log.push_str(
        "203.0.113.7 - - [07/Dec/2026:10:00:00 +0000] \"GET /index.php?id=1%27%20OR%20%271%27=%271 HTTP/1.1\" 200 512 \"-\" \"sqlmap/1.8\"\n",
    );
    log.push_str(
        "203.0.113.7 - - [07/Dec/2026:10:00:01 +0000] \"GET /```/.env HTTP/1.1\" 404 0 \"-\" \"sqlmap/1.8\"\n",
    );
    let r = traces::analyse(&log);
    let s = ToolkitState {
        tab: Tab::Traces,
        traces_report: Some(("auth.log".into(), r)),
        ..Default::default()
    };
    let found = s.findings();
    worded(&found);
    let report = report(&s, en());
    assert!(
        report.starts_with("# Traces — auth.log") || report.contains("— auth.log"),
        "{report}"
    );
    assert!(report.contains("- 203.0.113.50: 6 "), "{report}");
    assert!(report.contains("nora"), "{report}");
    // A line of the log cannot close the block it is shown in.
    let fences = report.matches("```").count();
    assert!(fences == 0 || fences == 2, "{report}");
}

#[test]
fn the_end_of_a_log_is_read_from_the_start_of_a_line() {
    let dir = std::env::temp_dir().join(format!("vyron-toolkit-end-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("auth.log");
    let lines: Vec<String> = (0..100).map(|i| format!("line {i:03}")).collect();
    std::fs::write(&file, lines.join("\n") + "\n").unwrap();
    assert_eq!(
        read_end(&file, 10_000).unwrap(),
        lines.join("\n") + "\n",
        "all of it"
    );
    let end = read_end(&file, 30).unwrap();
    assert!(end.starts_with("line "), "{end:?}");
    assert!(end.ends_with("line 099\n"));
    assert!(end.len() <= 30);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_window_opens_on_the_machine_of_the_lab() {
    let mut s = ToolkitState::default();
    s.show("https://nora.example.com/login");
    assert!(s.open);
    assert_eq!(s.target, "nora.example.com");
    // What the user typed stays.
    s.target = "192.0.2.4".into();
    s.show("https://other.example.com");
    assert_eq!(s.target, "192.0.2.4");
    assert!(!s.busy());
}

#[test]
fn a_job_that_stops_unexpectedly_says_so_and_frees_its_tab() {
    let mut app = vyron_panel::fake::Fake::default();
    let t = en();
    let lost = || -> Result<tls::Report, String> { panic!("a bug in the check") };
    let mut s = ToolkitState {
        tls_job: Some(Task::spawn(
            "vyron-test-lost-tls",
            &Default::default(),
            move |_| lost(),
        )),
        scan: Some(Task::spawn(
            "vyron-test-lost-scan",
            &Default::default(),
            |w| {
                w.send((22, None));
                panic!("a bug in the scan");
            },
        )),
        ..Default::default()
    };
    let start = std::time::Instant::now();
    while s.busy() {
        assert!(start.elapsed() < Duration::from_secs(10), "still busy");
        std::thread::sleep(Duration::from_millis(5));
        s.poll(&mut app);
    }
    // The check says it stopped, in its tab.
    let Some(Err(e)) = &s.tls else { panic!() };
    assert_eq!(e, &fill(t.task_lost, &[&t.tk_tab_tls]));
    // The scan keeps what it tried, and says it stopped.
    assert_eq!(s.tried.0, 1);
    assert!(!s.scanning());
    assert_eq!(
        app.said,
        [(
            vyron_core::log::Level::Error,
            fill(t.task_lost, &[&t.tk_tab_ports])
        )]
    );
}

/// The Security Toolkit, open on what `state` holds.
fn kit(host: Fake, mut state: ToolkitState) -> Stage<ToolkitState> {
    state.show("");
    Stage::with(host, state, |ui, view, host, t, colors| {
        view.poll(host);
        window(view, host, &ui.ctx().clone(), t, colors)
    })
}

/// Fails unless `parts` are on screen from top to bottom, in this order.
#[track_caller]
fn assert_in_order(stage: &Stage<ToolkitState>, parts: &[&str]) {
    stage.assert_shows(parts);
    let placed = stage.placed();
    let top = |part: &str| {
        let whole = placed.iter().find(|(text, _)| text == part);
        let found = whole.or_else(|| placed.iter().find(|(text, _)| text.contains(part)));
        found.unwrap().1.top()
    };
    for pair in parts.windows(2) {
        assert!(top(pair[0]) < top(pair[1]), "{pair:?}");
    }
}

#[test]
fn the_ports_tab_tries_this_computer_and_shows_what_answers() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let greeter = std::thread::spawn(move || {
        let (mut client, _) = listener.accept().unwrap();
        client.write_all(b"220 mail.nora.test ready\r\n").unwrap();
        // Until the other side is done.
        let _ = client.read(&mut [0; 8]);
    });
    let mut stage = kit(Fake::default(), ToolkitState::default());
    stage.write("machine or address", "127.0.0.1");
    // Nothing listens on the first port.
    stage.write("top", &format!("1,{port}"));
    stage.click("Scan");
    stage.wait(|p| p.view.tried.0 == 2 && !p.view.scanning());
    greeter.join().unwrap();
    let line = format!("{port}/tcp");
    stage.assert_shows(&[
        "1 open port out of 2 tried",
        &line,
        "220 mail.nora.test ready",
    ]);
    stage.assert_hides(&["No open port among those tried."]);
    stage.click("Report");
    let report = stage.host().scratch.pop().unwrap();
    assert!(
        report.starts_with("# Ports — 127.0.0.1") && report.contains(&line),
        "{report}"
    );
}

#[test]
fn a_machine_elsewhere_is_not_tried_without_leave_and_its_risks_are_ranked() {
    let open = |port| ports::Open {
        port,
        service: ports::service(port),
        banner: None,
    };
    let host = Fake {
        answer: "Close port 23 first.".into(),
        ..Default::default()
    };
    let mut stage = kit(host, ToolkitState::default());
    stage.write("machine or address", "203.0.113.5");
    stage.click("Scan");
    assert!(!stage.view().scanning() && stage.view().tried == (0, 0));
    stage.click("I have its owner's written permission");
    assert!(stage.view().may_scan());
    stage.write("top", "all of them");
    stage.assert_shows(&["Ports not understood"]);
    // What a scan of it would have found.
    stage.view().open_ports = vec![open(22), open(23), open(3389)];
    stage.view().tried = (100, 100);
    stage.draw();
    stage.assert_shows(&["3 open ports out of 100 tried", "23/tcp", "3389 (RDP)"]);
    assert_in_order(
        &stage,
        &[
            "Telnet open",
            "Windows remote desktop reachable",
            "SSH open",
        ],
    );
    stage.click("Explain and fix with AI");
    let asked = stage.host().asked.join("\n");
    assert!(asked.contains("- 23/tcp Telnet"), "{asked}");
    assert!(asked.contains("## To fix — Telnet open"), "{asked}");
    stage.assert_shows(&["Close port 23 first."]);
}

#[test]
fn the_tls_tab_shows_the_certificate_and_checks_the_server_typed() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let report = tls::Report {
        host: "vyron.test".into(),
        port: 443,
        protocol: "TLSv1_2".into(),
        cipher: "TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256".into(),
        untrusted: Some("self-signed".into()),
        chain: vec![certificate()],
        versions: vec![
            ("TLS 1.3", Some(false)),
            ("TLS 1.2", Some(true)),
            ("TLS 1.0", Some(true)),
        ],
    };
    let state = ToolkitState {
        tab: Tab::Tls,
        target: "vyron.test".into(),
        tls: Some(Ok(report)),
        ..Default::default()
    };
    let mut stage = kit(Fake::default(), state);
    let sha256 = certificate().sha256;
    stage.assert_shows(&[
        "TLSv1_2 · TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256",
        "TLS 1.3: refused",
        "TLS 1.2: accepted",
        "TLS 1.0: accepted",
        "1. CN=vyron.test",
        "2036-12-04 · EC 256 · ECDSA with SHA-256",
        &sha256,
    ]);
    assert_in_order(
        &stage,
        &["Certificate not trusted", "TLS 1.3 not supported"],
    );
    // A server that does not speak TLS, on the port typed.
    let server = std::thread::spawn(move || {
        let (mut client, _) = listener.accept().unwrap();
        let mut hello = [0; 6];
        client.read_exact(&mut hello).unwrap();
        client
            .write_all(b"HTTP/1.1 400 Bad Request\r\n\r\n")
            .unwrap();
        while client.read(&mut [0; 512]).is_ok_and(|n| n > 0) {}
        hello
    });
    stage.write("vyron.test", &format!("127.0.0.1:{port}"));
    stage.click("Check");
    stage.wait(|p| p.view.tls.is_some());
    let hello = server.join().unwrap();
    assert_eq!((hello[0], hello[5]), (0x16, 1), "the greeting of TLS");
    let Some(Err(why)) = &stage.view().tls else {
        panic!("not TLS")
    };
    let why = why.clone();
    stage.assert_shows(&[&why]);
    stage.assert_hides(&["CN=vyron.test", "Certificate not trusted"]);
}

#[test]
fn the_dns_tab_shows_the_records_and_who_may_forge_the_mail() {
    let state = ToolkitState {
        tab: Tab::Dns,
        target: "example.com".into(),
        dns: Some(Ok(dns::Domain {
            name: "example.com".into(),
            a: vec!["192.0.2.10".into()],
            mx: vec!["10 mx1.example.com".into(), "20 mx2.example.com".into()],
            spf: vec!["v=spf1 include:mail.example.net +all".into()],
            dmarc: vec!["v=DMARC1; p=reject; rua=mailto:nora@example.com".into()],
            dkim: vec![("selector1".into(), "p=abc".into())],
            dnssec: true,
            ..Default::default()
        })),
        ..Default::default()
    };
    let mut stage = kit(Fake::default(), state);
    stage.assert_shows(&[
        "192.0.2.10",
        "10 mx1.example.com\n20 mx2.example.com",
        "selector1._domainkey",
        "p=reject",
    ]);
    // The worst first, what is well set up last.
    assert_in_order(
        &stage,
        &["SPF open to everyone", "No CAA record", "DMARC enforced"],
    );
    stage.assert_hides(&["No DMARC", "DNSSEC off", "The domain receives no e-mail"]);
    // What is not a name is said, and not asked.
    stage.write("example.com", "not a domain!");
    stage.assert_shows(&["This is not a host name or an address."]);
    stage.click("Check");
    assert!(!stage.view().busy() && stage.view().dns.is_some());
}

#[test]
fn the_subdomains_tab_tells_the_names_that_still_answer() {
    let ip = |text: &str| text.parse::<IpAddr>().unwrap();
    let state = ToolkitState {
        tab: Tab::Subdomains,
        target: "example.com".into(),
        names: Some(Ok(vec![
            ("www.example.com".into(), vec![ip("192.0.2.1")]),
            ("old-admin.example.com".into(), vec![]),
            (
                "api.example.com".into(),
                vec![ip("192.0.2.7"), ip("2001:db8::7")],
            ),
        ])),
        ..Default::default()
    };
    let mut stage = kit(Fake::default(), state);
    stage.assert_shows(&["3 names, 2 still answering", "192.0.2.7, 2001:db8::7"]);
    // Each name has its state on its line.
    let placed = stage.placed();
    let line = |name: &str| {
        let row = placed.iter().find(|(text, _)| text == name).unwrap().1;
        let on_it = placed.iter().filter(|(_, r)| {
            r.left() > row.right() && r.center().y > row.top() && r.center().y < row.bottom()
        });
        on_it.map(|(text, _)| text.as_str()).collect::<Vec<_>>()
    };
    assert_eq!(line("www.example.com"), ["answers", "192.0.2.1"]);
    assert_eq!(line("old-admin.example.com"), ["no address"]);
    stage.click("Report");
    let report = stage.host().scratch.pop().unwrap();
    assert!(report.starts_with("# Subdomains — example.com"), "{report}");
    assert!(report.contains("- old-admin.example.com"), "{report}");
    assert!(!stage.view().open);
}

#[test]
fn the_passwords_tab_measures_what_is_typed_and_what_it_makes() {
    let mut stage = kit(
        Fake::default(),
        ToolkitState {
            tab: Tab::Passwords,
            ..Default::default()
        },
    );
    stage.write("password to measure", "Valentin75");
    // 18 bits for the word, 3.4 for each digit: 2^24.8 / 2 tries.
    stage.assert_shows(&[
        "Very weak",
        "≈ 25 bits of entropy",
        "graphics card): instantly",
        "10 tries a second): 17 days",
        "A word followed by digits",
        "Too short",
    ]);
    stage.assert_hides(&["Valentin75", "A common password"]);
    stage.click("Show");
    stage.assert_shows(&["Valentin75"]);
    let leaked = passwords::sha1_hex("Valentin75");
    stage.view().pwned = Some((leaked, Ok(1234)));
    stage.draw();
    stage.assert_shows(&["Found 1234 times in leaks"]);
    // One made at random is shown, then measured in its place.
    stage.click("Password");
    let made = stage.view().generated.clone();
    assert_eq!(made.chars().count(), 20);
    stage.assert_shows(&[&made]);
    stage.click("Measure");
    assert_eq!(stage.view().password, made);
    stage.assert_shows(&["Very strong", "graphics card): centuries"]);
    // The leaks were those of the other password.
    stage.assert_hides(&["Valentin75", "Found 1234 times", "Too short"]);
    // The one measured is not kept once the window is closed.
    stage.key(egui::Key::Escape, egui::Modifiers::NONE);
    assert!(stage.closed() && stage.view().password.is_empty());
}

#[test]
fn the_hashes_tab_names_a_hash_and_compares_the_checksums_of_a_file() {
    let folder = Folder::with(&[("setup.bin", "abc")]);
    let host = Fake {
        picked: Some(folder.0.join("setup.bin")),
        ..Default::default()
    };
    let mut stage = kit(
        host,
        ToolkitState {
            tab: Tab::Hashes,
            ..Default::default()
        },
    );
    stage.write("paste a hash", "5f4dcc3b5aa765d61d8327deb882cf99");
    stage.assert_shows(&["MD5", "NTLM", "never for passwords"]);
    stage.write("5f4dcc3b", &format!("$2b$12${}", "a".repeat(53)));
    stage.assert_shows(&["bcrypt", "Slow and salted: made to store passwords."]);
    stage.assert_hides(&["NTLM", "never for passwords"]);
    // The checksums of "abc", as the standards give them.
    stage.click("Choose a file…");
    stage.wait(|p| !p.view.busy());
    stage.assert_shows(&[
        "Nothing beside this file says whose it is.",
        "setup.bin",
        "900150983cd24fb0d6963f7d28e17f72",
        "a9993e364706816aba3e25717850c26c9cd0d89d",
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
    ]);
    stage.write(
        "expected checksum",
        "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD  setup.bin",
    );
    stage.assert_shows(&["Matches (SHA-256): the file is intact."]);
    stage.write("BA7816BF", "ba7816bf");
    stage.assert_shows(&["No checksum matches"]);
    // A text typed takes the place of the file.
    stage.write("or type a text", "nora");
    let sums = hashes::sums(b"nora");
    stage.assert_shows(&[&sums.md5]);
    stage.assert_hides(&["setup.bin", "900150983cd24fb0d6963f7d28e17f72"]);
    // What is copied is a checksum, not a configuration.
    stage.click(vyron_panel::icons::COPY);
    let said = stage.host().said.pop().map(|(_, text)| text);
    assert_eq!(said.as_deref(), Some("Copied to the clipboard."));
}

#[test]
fn the_mail_tab_follows_the_route_and_tells_a_forged_sender() {
    let mut stage = kit(
        Fake::default(),
        ToolkitState {
            tab: Tab::Mail,
            ..Default::default()
        },
    );
    stage.write("Received: from", "Subject: hello");
    stage.assert_shows(&["No From: field in this text"]);
    stage.write(
        "Subject: hello",
        "Received: from relay.example.org (relay.example.org [192.0.2.20]) by mx.example.com; Mon, 07 Dec 2026 12:00:07 +0000\n\
Received: from laptop.example.net ([198.51.100.4]) by relay.example.org; Mon, 07 Dec 2026 10:00:05 +0000\n\
Authentication-Results: mx.example.com; spf=softfail; dkim=pass; dmarc=fail\n\
From: \"Nora Petit\" <nora@example.com>\n\
Reply-To: nora.petit@other.example\n\
Subject: Your invoice\n\
Date: Mon, 07 Dec 2026 10:00:00 +0000\n",
    );
    stage.assert_shows(&[
        "Nora Petit <nora@example.com>",
        "nora.petit@other.example",
        "SPF: softfail",
        "DKIM: pass",
        "DMARC: fail",
        "[198.51.100.4]",
        "+5 s",
        "+7202 s",
        "DMARC did not pass",
    ]);
    stage.assert_hides(&["No From: field"]);
    // The first server first.
    assert_in_order(&stage, &["laptop.example.net", "[192.0.2.20]"]);
    // One that is what it says, in its place, then told to the editor.
    stage.write(
        "Received: from relay",
        "Received: from out.example.com ([192.0.2.30]) by mx.example.net; Mon, 07 Dec 2026 10:00:09 +0000\n\
Authentication-Results: mx.example.net; spf=pass; dkim=pass; dmarc=pass\n\
From: nora@example.com\n\
Subject: Lunch\n\
Date: Mon, 07 Dec 2026 10:00:00 +0000\n",
    );
    stage.assert_shows(&["SPF: pass", "the sender really is the domain shown"]);
    stage.assert_hides(&["DMARC did not pass", "nora.petit@other.example"]);
    stage.click("Report");
    let report = stage.host().scratch.pop().unwrap();
    assert!(
        report.contains("1. out.example.com [192.0.2.30] → mx.example.net (+9 s)"),
        "{report}"
    );
}

#[test]
fn the_keys_tab_tells_a_private_key_without_a_passphrase_and_forgets_it() {
    let folder = Folder::with(&[]);
    let der = folder.0.join("server.crt");
    std::fs::write(&der, include_bytes!("toolkit/test_cert.der")).unwrap();
    let host = Fake {
        picked: Some(der),
        ..Default::default()
    };
    let mut stage = kit(
        host,
        ToolkitState {
            tab: Tab::Keys,
            ..Default::default()
        },
    );
    stage.click("Choose a file…");
    stage.assert_shows(&[
        "#1 Certificate — CN=vyron.test · EC 256 · ECDSA with SHA-256 · valid until 2036-12-04",
        "Self-signed certificate",
    ]);
    stage.assert_hides(&["A private key without a passphrase"]);
    // A key pasted in its place; its words are made here, not a real one.
    let label = format!("RSA {} KEY", "PRIVATE");
    let pasted = format!("-----BEGIN {label}-----\nbWFkZSB1cA==\n-----END {label}-----\n");
    stage.write("BEGIN CERTIFICATE", &pasted);
    let title = format!("#1 Private key — {label}");
    stage.assert_shows(&[&title, "A private key without a passphrase"]);
    stage.assert_hides(&["vyron.test"]);
    stage.key(egui::Key::Escape, egui::Modifiers::NONE);
    assert!(stage.closed());
    assert!(stage.view().keys.is_empty() && stage.view().key_items.is_empty());
}

#[test]
fn the_traces_tab_reads_a_log_and_writes_the_rules_that_block() {
    let mut log = String::new();
    for i in 0..12 {
        log.push_str(&format!(
            "Dec  7 03:12:{i:02} vps sshd[811]: Failed password for root from 203.0.113.50 port 4{i:03} ssh2\n"
        ));
    }
    log.push_str("Dec  7 03:13:00 vps sshd[812]: Accepted password for nora from 203.0.113.50 port 5000 ssh2\n");
    log.push_str("198.51.100.7 - - [07/Dec/2026:10:00:00 +0000] \"GET /.env HTTP/1.1\" 200 512 \"-\" \"curl/8\"\n");
    for _ in 0..6 {
        log.push_str("Dec  7 04:00:00 vps sshd[813]: Failed password for nora from 192.168.1.20 port 6000 ssh2\n");
    }
    let folder = Folder::with(&[("auth.log", &log)]);
    let host = Fake {
        picked: Some(folder.0.join("auth.log")),
        ..Default::default()
    };
    let mut stage = kit(
        host,
        ToolkitState {
            tab: Tab::Traces,
            ..Default::default()
        },
    );
    stage.click("Open a log…");
    stage.wait(|p| p.view.traces_report.is_some());
    stage.assert_shows(&[
        "auth.log",
        "20 lines read: 19 logins, 1 web request",
        "A login succeeded after many failures",
        "nora ← 203.0.113.50 (12)",
        "/.env → 200",
    ]);
    // Another one, pasted: a robot outside and a colleague who forgot.
    let tries = |ip: &str| {
        let line = format!(
            "Dec  8 01:00:00 vps sshd[9]: Failed password for root from {ip} port 7000 ssh2\n"
        );
        line.repeat(12)
    };
    stage.write(
        "Dec  7 03:12:01",
        &(tries("203.0.113.60") + &tries("192.168.1.20")),
    );
    stage.assert_shows(&["24 lines read: 24 logins", "2 × ", "Dec  8 01:00:00"]);
    stage.assert_hides(&["203.0.113.50", "/.env"]);
    stage.click("Open in the editor");
    let rules = stage.host().scratch.pop().unwrap();
    assert!(
        rules.contains("sudo ufw insert 1 deny from 203.0.113.60\n"),
        "{rules}"
    );
    assert!(rules.contains("[sshd]"), "{rules}");
    assert!(!rules.contains("192.168.1.20"), "not the local network");
    assert!(!stage.view().open);
}

/// A state that holds a password, one made at random, and a private key.
fn with_secrets(tab: Tab) -> ToolkitState {
    let label = format!("RSA {} KEY", "PRIVATE");
    let keys = format!("-----BEGIN {label}-----\nbWFkZSB1cA==\n-----END {label}-----\n");
    ToolkitState {
        tab,
        password: "Valentin75".into(),
        pwned: Some((passwords::sha1_hex("Valentin75"), Ok(3))),
        generated: "made-at-random".into(),
        key_items: keys::parse(&keys),
        keys,
        ..Default::default()
    }
}

#[track_caller]
fn assert_forgotten(s: &ToolkitState, how: &str) {
    assert!(!s.open, "{how}: still open");
    assert!(s.password.is_empty(), "{how}: the password typed");
    assert!(s.generated.is_empty(), "{how}: the password made");
    assert!(s.pwned.is_none(), "{how}: its leaks");
    assert!(s.keys.is_empty(), "{how}: the keys");
    assert!(s.key_items.is_empty(), "{how}: what was read of them");
}

#[test]
fn whatever_way_the_window_closes_the_secrets_are_forgotten() {
    let mut stage = kit(Fake::default(), with_secrets(Tab::Passwords));
    stage.assert_shows(&["made-at-random"]);
    stage.key(egui::Key::Escape, egui::Modifiers::NONE);
    assert_forgotten(stage.view(), "Escape");
    stage.view().show("");
    stage.draw();
    stage.assert_hides(&["made-at-random", "Found 3 times"]);

    let mut stage = kit(Fake::default(), with_secrets(Tab::Passwords));
    stage.click(vyron_panel::icons::CLOSE);
    assert_forgotten(stage.view(), "the cross");

    let mut stage = kit(Fake::default(), with_secrets(Tab::Keys));
    stage.click("Report");
    assert_forgotten(stage.view(), "the report");
    let report = stage.host().scratch.pop().unwrap();
    assert!(report.contains("#1 Private key"), "{report}");

    let mut state = with_secrets(Tab::Keys);
    state.ai = Some(AiJob::answered("Replace this key."));
    let mut stage = kit(Fake::default(), state);
    stage.click(en().ms_to_editor);
    assert_forgotten(stage.view(), "to the editor");
    assert_eq!(stage.host().scratch, ["Replace this key."]);
    assert!(stage.view().ai.is_none(), "what the model said of the keys");

    let mut state = with_secrets(Tab::Traces);
    let line =
        "Dec  7 03:12:01 vps sshd[8]: Failed password for root from 203.0.113.50 port 4 ssh2\n";
    state.traces_report = Some(("auth.log".into(), traces::analyse(&line.repeat(12))));
    let mut stage = kit(Fake::default(), state);
    stage.click("Open in the editor");
    assert_forgotten(stage.view(), "the rules");
    assert!(stage.host().scratch[0].contains("203.0.113.50"));
}

#[test]
fn a_secret_forgotten_does_not_come_back_with_undo() {
    for (tab, hint) in [
        (Tab::Passwords, "password to measure"),
        (Tab::Keys, "-----BEGIN CERTIFICATE-----"),
    ] {
        let state = ToolkitState {
            tab,
            ..Default::default()
        };
        let mut stage = kit(Fake::default(), state);
        stage.write(hint, "Valentin75");
        let held = |s: &ToolkitState| format!("{}{}", s.password, s.keys);
        // Long enough for the field to keep it for its undo.
        stage.draw();
        assert_eq!(held(stage.view()), "Valentin75");
        stage.key(egui::Key::Escape, egui::Modifiers::NONE);
        stage.view().show("");
        stage.draw();
        stage.click(hint);
        stage.key(egui::Key::Z, egui::Modifiers::COMMAND);
        assert_eq!(held(stage.view()), "", "{tab:?}");
    }
}

#[test]
fn a_leak_looked_for_is_forgotten_with_its_password() {
    let (go, wait) = std::sync::mpsc::channel::<()>();
    let mut state = with_secrets(Tab::Passwords);
    let work = move |_: &task::Worker<()>| {
        let _ = wait.recv();
        Ok(12)
    };
    let job = Task::spawn("vyron-test-leak", &Default::default(), work);
    state.pwned_job = Some((passwords::sha1_hex("Valentin75"), job));
    let mut stage = kit(Fake::default(), state);
    stage.key(egui::Key::Escape, egui::Modifiers::NONE);
    assert!(!stage.view().busy(), "nothing is awaited any more");
    drop(go);
    assert_forgotten(stage.view(), "Escape");
}

#[test]
fn a_salted_hash_is_not_called_unsalted() {
    let mut stage = kit(
        Fake::default(),
        ToolkitState {
            tab: Tab::Hashes,
            ..Default::default()
        },
    );
    let mut shown = "paste a hash".to_owned();
    for (start, name) in [
        ("$1$", "MD5 crypt"),
        ("$apr1$", "Apache MD5"),
        ("$P$", "phpass"),
        ("{SSHA}", "LDAP SHA-1"),
    ] {
        let hash = format!("{start}{}", "a".repeat(31));
        stage.write(&shown, &hash);
        stage.assert_shows(&[name, "Salted, but", "Argon2id"]);
        stage.assert_hides(&["unsalted", "made to store passwords"]);
        shown = hash;
    }
    // The same one, without the salt.
    stage.write(&shown, &format!("{{SHA}}{}", "a".repeat(28)));
    stage.assert_shows(&["LDAP SHA-1", "Fast and unsalted"]);
}

#[test]
fn an_address_to_block_is_one_the_log_shows_attacking() {
    let failures = |n: usize| {
        "Dec  8 01:00:00 vps sshd[9]: Failed password for root from 203.0.113.60 port 7000 ssh2\n"
            .repeat(n)
    };
    let mut stage = kit(
        Fake::default(),
        ToolkitState {
            tab: Tab::Traces,
            ..Default::default()
        },
    );
    stage.write("Dec  7 03:12:01", &failures(8));
    stage.assert_shows(&["Passwords tried in bursts on SSH", "203.0.113.60 (8)"]);
    stage.assert_hides(&["No trace of an attack"]);
    // A password mistyped a few times: neither one nor the other.
    stage.write("Failed password for root", &failures(4));
    stage.assert_shows(&["No trace of an attack in this log"]);
    stage.click("Open in the editor");
    let rules = stage.host().scratch.pop().unwrap();
    assert!(!rules.contains("203.0.113.60"), "{rules}");
}

#[test]
fn when_an_address_was_last_seen_is_shown_whole() {
    let mut stage = kit(
        Fake::default(),
        ToolkitState {
            tab: Tab::Traces,
            ..Default::default()
        },
    );
    stage.write(
        "Dec  7 03:12:01",
        "2026-12-07T10:15:42.123456+00:00 vps sshd[811]: Failed password for root from 203.0.113.50 port 4 ssh2\n",
    );
    assert!(
        stage
            .texts()
            .contains(&"2026-12-07T10:15:42+00:00".to_owned()),
        "{:#?}",
        stage.texts()
    );
}

#[test]
fn an_address_has_no_domain_to_ask_about_and_the_tabs_say_so() {
    for (tab, button) in [(Tab::Dns, "Check"), (Tab::Subdomains, "Search")] {
        for address in ["192.0.2.4", "[2001:db8::7]"] {
            let state = ToolkitState {
                tab,
                target: "example.com".into(),
                ..Default::default()
            };
            let mut stage = kit(Fake::default(), state);
            stage.assert_hides(&["This is an address"]);
            stage.write("example.com", address);
            stage.assert_shows(&["This is an address: type a domain name"]);
            stage.click(button);
            stage.click(address);
            stage.key(egui::Key::Enter, egui::Modifiers::NONE);
            assert!(!stage.view().busy());
        }
    }
}

/// The Security Toolkit in French, open on what `state` holds.
fn kit_in_french(mut state: ToolkitState) -> Stage<ToolkitState> {
    state.show("");
    Stage::with(Fake::default(), state, |ui, view, host, _, colors| {
        view.poll(host);
        let t = Locale::Fr.strings();
        window(view, host, &ui.ctx().clone(), t, colors)
    })
}

#[test]
fn what_went_wrong_is_said_in_the_language_of_the_interface() {
    let on = |tab| ToolkitState {
        tab,
        target: "example.com".into(),
        ..Default::default()
    };
    // A real port where nothing listens.
    let closed = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = closed.local_addr().unwrap().port();
    drop(closed);
    let refused = tls::check("127.0.0.1", port, Duration::from_secs(8)).map(|_| ());
    let mut state = on(Tab::Tls);
    state.tls = Some(Err(refused.unwrap_err()));
    let stage = kit_in_french(state);
    stage.assert_shows(&["connexion refusée : rien ne répond à cette adresse"]);
    stage.assert_hides(&["os error"]);
    // One that takes the call and says nothing.
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = silent.local_addr().unwrap().port();
    let late = tls::check("127.0.0.1", port, Duration::from_millis(100)).map(|_| ());
    let mut state = on(Tab::Tls);
    state.tls = Some(Err(late.unwrap_err()));
    kit_in_french(state).assert_shows(&["pas de réponse à temps"]);
    // A server that speaks something else.
    let mut state = on(Tab::Tls);
    let other = "received corrupt message of type InvalidContentType";
    state.tls = Some(Err(other.into()));
    kit_in_french(state).assert_shows(&["Aucune connexion TLS", other]);

    let mut state = on(Tab::Dns);
    state.dns = Some(Err("io: Connection refused (os error 111)".into()));
    kit_in_french(state).assert_shows(&["connexion refusée"]);
    let mut state = on(Tab::Dns);
    state.dns = Some(Err("nora.example: NXDOMAIN".into()));
    let stage = kit_in_french(state);
    stage.assert_shows(&["« nora.example » n'a pas d'adresse : vérifiez le nom."]);
    stage.assert_hides(&["NXDOMAIN"]);

    // The two sources of the names failed, each its way.
    let mut state = on(Tab::Subdomains);
    state.names = Some(Err("timeout: global\nhost not found".into()));
    let stage = kit_in_french(state);
    stage.assert_shows(&["pas de réponse à temps", "serveur introuvable"]);
    stage.assert_hides(&["timeout", "not found"]);

    let mut state = with_secrets(Tab::Passwords);
    let key = passwords::sha1_hex(&state.password);
    state.pwned = Some((key, Err("host not found".into())));
    let stage = kit_in_french(state);
    stage.assert_shows(&["serveur introuvable"]);
    stage.assert_hides(&["host not found"]);
}

#[test]
fn the_report_of_a_pasted_log_says_what_it_is_of() {
    let mut stage = kit(
        Fake::default(),
        ToolkitState {
            tab: Tab::Traces,
            ..Default::default()
        },
    );
    stage.write(
        "Dec  7 03:12:01",
        "Dec  8 01:00:00 vps sshd[9]: Failed password for root from 203.0.113.60 port 7000 ssh2\n",
    );
    stage.click("Report");
    let report = stage.host().scratch.pop().unwrap();
    assert!(
        report.starts_with("# Attack traces — pasted log\n"),
        "{report}"
    );
}
