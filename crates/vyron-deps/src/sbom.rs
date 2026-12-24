//! The software bill of materials of a project, in CycloneDX 1.6: every
//! dependency with its package URL, and the known vulnerabilities found
//! by the last check, with their fix. Read by Dependency-Track, GitHub,
//! GitLab, Grype and the other tools of the supply chain.

use crate::{Dependency, Ecosystem, Findings};
use serde_json::{Value, json};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::Path;

/// A version a package URL can carry: `1.2.3` for `^1.2.3`, nothing for
/// `*` or a range.
fn plain_version(d: &Dependency) -> Option<String> {
    if let Some(v) = &d.resolved {
        return Some(v.trim_start_matches('v').to_owned());
    }
    let v = d
        .wanted
        .trim()
        .trim_start_matches(['^', '~', '=', 'v', ' '])
        .to_owned();
    let ok = !v.is_empty()
        && v.chars().next().is_some_and(|c| c.is_ascii_digit())
        && !v.contains([' ', '<', '>', ',', '|', '*']);
    ok.then_some(v)
}

/// A string of a package URL, its reserved characters escaped.
fn escape(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '@' => "%40".to_owned(),
            ' ' => "%20".to_owned(),
            '?' => "%3F".to_owned(),
            '#' => "%23".to_owned(),
            _ => c.to_string(),
        })
        .collect()
}

/// The package URL of a dependency: `pkg:cargo/serde@1.0.228`.
pub fn purl(d: &Dependency) -> String {
    let (kind, name) = match d.ecosystem {
        Ecosystem::Cargo => ("cargo", escape(&d.name)),
        Ecosystem::Npm => (
            "npm",
            // `@scope/name`: the scope is the namespace.
            match d.name.strip_prefix('@').and_then(|n| n.split_once('/')) {
                Some((scope, name)) => format!("%40{}/{}", escape(scope), escape(name)),
                None => escape(&d.name),
            },
        ),
        Ecosystem::PyPI => ("pypi", escape(&d.name.to_lowercase().replace('_', "-"))),
        Ecosystem::Go => ("golang", escape(&d.name)),
        // Rythme has no kind of its own in package URLs.
        Ecosystem::Rythme => ("generic", escape(&d.name)),
    };
    match plain_version(d) {
        Some(v) => format!("pkg:{kind}/{name}@{}", escape(&v)),
        None => format!("pkg:{kind}/{name}"),
    }
}

/// A serial number made from what the bill holds, written as a UUID.
fn serial(text: &str) -> String {
    let half = |salt: u8| {
        let mut h = DefaultHasher::new();
        salt.hash(&mut h);
        text.hash(&mut h);
        h.finish()
    };
    let hex = format!("{:016x}{:016x}", half(1), half(2));
    format!(
        "urn:uuid:{}-{}-4{}-a{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[13..16],
        &hex[17..20],
        &hex[20..32]
    )
}

/// The bill of a project named `project`, made at `timestamp` (RFC 3339)
/// by VYRON `tool_version`. Paths of manifests are written from `root`.
pub fn cyclonedx(
    project: &str,
    root: &Path,
    deps: &[Dependency],
    findings: Option<&Findings>,
    timestamp: &str,
    tool_version: &str,
) -> String {
    let mut components: Vec<Value> = Vec::new();
    let mut refs: Vec<String> = Vec::new();
    let mut vulnerabilities: Vec<Value> = Vec::new();
    for d in deps {
        let reference = purl(d);
        if refs.contains(&reference) {
            continue;
        }
        refs.push(reference.clone());
        let manifest = d
            .manifest
            .strip_prefix(root)
            .unwrap_or(&d.manifest)
            .to_string_lossy()
            .replace('\\', "/");
        let mut component = json!({
            "type": "library",
            "bom-ref": reference,
            "name": d.name,
            "purl": reference,
            "scope": if d.dev { "optional" } else { "required" },
            "properties": [
                {"name": "vyron:ecosystem", "value": d.ecosystem.name()},
                {"name": "vyron:manifest", "value": manifest},
                {"name": "vyron:requested", "value": d.wanted},
            ],
        });
        if let Some(v) = plain_version(d) {
            component["version"] = json!(v);
        }
        components.push(component);
        let Some(f) = findings else {
            continue;
        };
        for a in f.advisories_of(d) {
            let severity = a
                .severity
                .as_deref()
                .map(|s| match s.to_ascii_uppercase().as_str() {
                    "CRITICAL" => "critical",
                    "HIGH" => "high",
                    "MODERATE" | "MEDIUM" => "medium",
                    "LOW" => "low",
                    _ => "unknown",
                })
                .unwrap_or("unknown");
            let mut v = json!({
                "bom-ref": format!("{}#{}", a.id, reference),
                "id": a.id,
                "source": {"name": "OSV", "url": a.url()},
                "ratings": [{"source": {"name": "OSV"}, "severity": severity}],
                "description": a.summary,
                "affects": [{"ref": reference}],
            });
            if !a.aliases.is_empty() {
                v["references"] = Value::Array(
                    a.aliases
                        .iter()
                        .map(|id| {
                            json!({
                                "id": id,
                                "source": {"name": "OSV", "url": format!("https://osv.dev/vulnerability/{id}")}
                            })
                        })
                        .collect(),
                );
            }
            if let Some(fix) = a.fix_for(d.version()) {
                v["recommendation"] = json!(format!("Upgrade {} to {fix}", d.name));
            }
            vulnerabilities.push(v);
        }
    }
    let mut bom = json!({
        "bomFormat": "CycloneDX",
        "specVersion": "1.6",
        "version": 1,
        "metadata": {
            "timestamp": timestamp,
            "tools": {"components": [{
                "type": "application",
                "name": "VYRON",
                "version": tool_version,
            }]},
            "component": {"type": "application", "bom-ref": "project", "name": project},
        },
        "components": components,
        "dependencies": [{"ref": "project", "dependsOn": refs}],
    });
    if findings.is_some() {
        bom["vulnerabilities"] = Value::Array(vulnerabilities);
    }
    bom["serialNumber"] = json!(serial(&bom.to_string()));
    serde_json::to_string_pretty(&bom).unwrap_or_default() + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Advisory;
    use std::path::PathBuf;

    fn dep(ecosystem: Ecosystem, name: &str, wanted: &str, resolved: Option<&str>) -> Dependency {
        Dependency {
            ecosystem,
            name: name.into(),
            wanted: wanted.into(),
            resolved: resolved.map(Into::into),
            dev: false,
            manifest: PathBuf::from("/p/web/package.json"),
            line: 0,
        }
    }

    #[test]
    fn package_urls_follow_each_ecosystem() {
        assert_eq!(
            purl(&dep(Ecosystem::Cargo, "serde", "1", Some("1.0.228"))),
            "pkg:cargo/serde@1.0.228"
        );
        assert_eq!(
            purl(&dep(Ecosystem::Npm, "@types/node", "^22.1.0", None)),
            "pkg:npm/%40types/node@22.1.0"
        );
        assert_eq!(
            purl(&dep(Ecosystem::PyPI, "Flask_Login", ">=0.6", None)),
            "pkg:pypi/flask-login"
        );
        assert_eq!(
            purl(&dep(
                Ecosystem::Go,
                "github.com/gin-gonic/gin",
                "v1.10.0",
                None
            )),
            "pkg:golang/github.com/gin-gonic/gin@1.10.0"
        );
    }

    #[test]
    fn writes_components_and_their_vulnerabilities() {
        let mut lodash = dep(Ecosystem::Npm, "lodash", "^4.17.0", Some("4.17.20"));
        lodash.dev = false;
        let mut jest = dep(Ecosystem::Npm, "jest", "^29.0.0", None);
        jest.dev = true;
        let deps = vec![lodash.clone(), jest, lodash.clone()];
        let mut findings = Findings::default();
        findings.advisories.insert(
            (Ecosystem::Npm, "lodash".into(), "4.17.20".into()),
            vec![Advisory {
                id: "GHSA-35jh-r3h4-6jhm".into(),
                summary: "Command Injection in lodash".into(),
                severity: Some("HIGH".into()),
                fixed: vec!["4.17.21".into()],
                aliases: vec!["CVE-2021-23337".into()],
            }],
        );
        let text = cyclonedx(
            "shop",
            Path::new("/p"),
            &deps,
            Some(&findings),
            "2026-12-06T10:00:00Z",
            "0.9.0",
        );
        let bom: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(bom["bomFormat"], "CycloneDX");
        assert_eq!(bom["specVersion"], "1.6");
        assert!(
            bom["serialNumber"]
                .as_str()
                .unwrap()
                .starts_with("urn:uuid:")
        );
        assert_eq!(bom["serialNumber"].as_str().unwrap().len(), 45);
        let components = bom["components"].as_array().unwrap();
        assert_eq!(components.len(), 2, "the same package once");
        assert_eq!(components[0]["purl"], "pkg:npm/lodash@4.17.20");
        assert_eq!(components[0]["properties"][1]["value"], "web/package.json");
        assert_eq!(components[1]["scope"], "optional");
        assert_eq!(
            bom["dependencies"][0]["dependsOn"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        let v = &bom["vulnerabilities"][0];
        assert_eq!(v["id"], "GHSA-35jh-r3h4-6jhm");
        assert_eq!(v["ratings"][0]["severity"], "high");
        assert_eq!(v["affects"][0]["ref"], "pkg:npm/lodash@4.17.20");
        assert_eq!(v["recommendation"], "Upgrade lodash to 4.17.21");
        assert_eq!(v["references"][0]["id"], "CVE-2021-23337");
        // Without a check, no vulnerabilities are claimed.
        let bare = cyclonedx("shop", Path::new("/p"), &deps, None, "", "0.9.0");
        assert!(!bare.contains("\"vulnerabilities\""));
    }
}
