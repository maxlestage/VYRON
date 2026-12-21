//! What each tool of the Security Toolkit computes from what it is given:
//! the findings of each tab, the report sent to the model and the editor,
//! and the words shown.

use super::*;
use vyron_core::Locale;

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
    tls::parse_cert(include_bytes!(
        "../../vyron-insight/src/toolkit/test_cert.der"
    ))
    .unwrap()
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
    let der = include_bytes!("../../vyron-insight/src/toolkit/test_cert.der");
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
