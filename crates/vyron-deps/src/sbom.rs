//! The software bill of materials of a project, in CycloneDX 1.6: every
//! package it is made of with its package URL, its licence, and those it
//! brings, and the known vulnerabilities found by the last check, with
//! their fix. Read by Dependency-Track, GitHub,
//! GitLab, Grype and the other tools of the supply chain.

use crate::licence::Licence;
use crate::{Dependency, Ecosystem, Findings, Part, Whole};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::Path;

/// A version a package URL can carry: `1.2.3` for `^1.2.3`, nothing for
/// `*` or a range. Go keeps the `v` of its versions.
fn plain_version(
    ecosystem: Ecosystem,
    resolved: Option<&str>,
    wanted: Option<&str>,
) -> Option<String> {
    if ecosystem == Ecosystem::Go {
        return resolved.or(wanted).map(str::to_owned);
    }
    if let Some(v) = resolved {
        return Some(v.trim_start_matches('v').to_owned());
    }
    let v = wanted?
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
    let version = plain_version(d.ecosystem, d.resolved.as_deref(), Some(&d.wanted));
    url(d.ecosystem, &d.name, version.as_deref())
}

/// That of a package the project is made of: from Git, it says where.
fn purl_of(part: &Part) -> String {
    let version = version_of(part);
    let url = url(part.ecosystem, &part.name, version.as_deref());
    match &part.origin {
        Some(origin) => {
            let origin = origin.strip_prefix("git+").unwrap_or(origin);
            let kept = |b: u8| b.is_ascii_alphanumeric() || b"-_.~/:".contains(&b);
            let origin: String = origin
                .bytes()
                .map(|b| match kept(b) {
                    true => (b as char).to_string(),
                    false => format!("%{b:02X}"),
                })
                .collect();
            format!("{url}?vcs_url=git%2B{origin}")
        }
        None => url,
    }
}

fn version_of(part: &Part) -> Option<String> {
    plain_version(
        part.ecosystem,
        part.version.as_deref(),
        part.wanted.as_deref(),
    )
}

fn url(ecosystem: Ecosystem, name: &str, version: Option<&str>) -> String {
    let (kind, name) = match ecosystem {
        Ecosystem::Cargo => ("cargo", escape(name)),
        Ecosystem::Npm => (
            "npm",
            // `@scope/name`: the scope is the namespace.
            match name.strip_prefix('@').and_then(|n| n.split_once('/')) {
                Some((scope, name)) => format!("%40{}/{}", escape(scope), escape(name)),
                None => escape(name),
            },
        ),
        Ecosystem::PyPI => ("pypi", escape(&name.to_lowercase().replace('_', "-"))),
        Ecosystem::Go => ("golang", escape(name)),
        // Rythme has no kind of its own in package URLs.
        Ecosystem::Rythme => ("generic", escape(name)),
    };
    match version {
        Some(v) => format!("pkg:{kind}/{name}@{}", escape(v)),
        None => format!("pkg:{kind}/{name}"),
    }
}

/// A licence, as CycloneDX writes it: one of SPDX, several put together,
/// or the words of the author.
fn licence(l: &Licence) -> Value {
    if !l.known {
        json!([{"license": {"name": l.text}}])
    } else if l.text.contains([' ', '+']) || l.text.starts_with("LicenseRef-") {
        json!([{"expression": l.text}])
    } else {
        json!([{"license": {"id": l.text}}])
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
    whole: &Whole,
    findings: Option<&Findings>,
    timestamp: &str,
    tool_version: &str,
) -> String {
    let mut components: Vec<Value> = Vec::new();
    let refs: Vec<String> = whole.parts.iter().map(purl_of).collect();
    let mut seen: HashSet<&str> = HashSet::new();
    let mut links: Vec<Value> = Vec::new();
    let mut vulnerabilities: Vec<Value> = Vec::new();
    let named = |i: &usize| whole.parts[*i].wanted.is_some();
    let of = |list: &mut dyn Iterator<Item = usize>| {
        let mut list: Vec<&str> = list.map(|i| refs[i].as_str()).collect();
        list.sort_unstable();
        list.dedup();
        list.into_iter().map(str::to_owned).collect::<Vec<_>>()
    };
    links.push(json!({
        "ref": "project",
        "dependsOn": of(&mut (0..whole.parts.len()).filter(named)),
    }));
    for (part, reference) in whole.parts.iter().zip(&refs) {
        if !seen.insert(reference) {
            continue;
        }
        let file = part
            .file
            .strip_prefix(root)
            .unwrap_or(&part.file)
            .to_string_lossy()
            .replace('\\', "/");
        let mut properties = vec![
            json!({"name": "vyron:ecosystem", "value": part.ecosystem.name()}),
            json!({"name": "vyron:manifest", "value": file}),
        ];
        if let Some(wanted) = &part.wanted {
            properties.push(json!({"name": "vyron:requested", "value": wanted}));
        }
        let mut component = json!({
            "type": "library",
            "bom-ref": reference,
            "name": part.name,
            "purl": reference,
            "scope": if part.dev { "optional" } else { "required" },
            "properties": properties,
        });
        if let Some(v) = version_of(part) {
            component["version"] = json!(v);
        }
        if let Some(l) = &part.licence {
            component["licenses"] = licence(l);
        }
        if let Some((algorithm, digest)) = &part.digest {
            component["hashes"] = json!([{"alg": algorithm, "content": digest}]);
        }
        components.push(component);
        // Go does not say who brings whom: nothing is claimed of it.
        if part.ecosystem != Ecosystem::Go {
            links.push(json!({
                "ref": reference,
                "dependsOn": of(&mut part.brings.iter().copied()),
            }));
        }
        let Some(f) = findings else {
            continue;
        };
        for a in f.advisories_in(part) {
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
            if let Some(fix) = a.fix_for(part.version.as_deref().unwrap_or_default()) {
                v["recommendation"] = json!(format!("Upgrade {} to {fix}", part.name));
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
        "dependencies": links,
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
            "pkg:golang/github.com/gin-gonic/gin@v1.10.0"
        );
    }

    #[test]
    fn writes_components_and_their_vulnerabilities() {
        let mut lodash = dep(Ecosystem::Npm, "lodash", "^4.17.0", Some("4.17.20"));
        lodash.dev = false;
        let mut jest = dep(Ecosystem::Npm, "jest", "^29.0.0", None);
        jest.dev = true;
        let deps = vec![lodash.clone(), jest, lodash.clone()];
        let mut whole = crate::whole(Path::new("/p"), &deps, &crate::Kept::default());
        assert_eq!(whole.parts.len(), 2, "the same package once");
        // `jest` brings `chalk`, which the project does not name.
        let (jest, lodash_at) = (0, 1);
        whole.parts[lodash_at].licence = Some(Licence::spdx("MIT"));
        whole.parts[lodash_at].digest = Some(("SHA-256", "ab".repeat(32)));
        whole.parts[jest].licence = Licence::written("MIT/Apache-2.0");
        whole.parts.push(Part {
            name: "chalk".into(),
            version: Some("5.3.0".into()),
            wanted: None,
            licence: Licence::written("Ask Nora Petit"),
            brings: Vec::new(),
            ..whole.parts[jest].clone()
        });
        whole.parts[jest].brings = vec![2];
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
            &whole,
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
        assert_eq!(components.len(), 3);
        assert_eq!(components[1]["purl"], "pkg:npm/lodash@4.17.20");
        assert_eq!(components[1]["properties"][1]["value"], "web/package.json");
        assert_eq!(components[1]["licenses"][0]["license"]["id"], "MIT");
        assert_eq!(components[1]["hashes"][0]["alg"], "SHA-256");
        assert_eq!(components[0]["scope"], "optional");
        assert_eq!(
            components[0]["licenses"][0]["expression"],
            "MIT OR Apache-2.0"
        );
        assert_eq!(
            components[2]["licenses"][0]["license"]["name"],
            "Ask Nora Petit"
        );
        // The project brings the two it names, and one of them the third.
        let links = &bom["dependencies"];
        assert_eq!(
            links[0]["dependsOn"],
            json!(["pkg:npm/jest@29.0.0", "pkg:npm/lodash@4.17.20"])
        );
        assert_eq!(links[1]["ref"], "pkg:npm/jest@29.0.0");
        assert_eq!(links[1]["dependsOn"], json!(["pkg:npm/chalk@5.3.0"]));
        let v = &bom["vulnerabilities"][0];
        assert_eq!(v["id"], "GHSA-35jh-r3h4-6jhm");
        assert_eq!(v["ratings"][0]["severity"], "high");
        assert_eq!(v["affects"][0]["ref"], "pkg:npm/lodash@4.17.20");
        assert_eq!(v["recommendation"], "Upgrade lodash to 4.17.21");
        assert_eq!(v["references"][0]["id"], "CVE-2021-23337");
        // Without a check, no vulnerabilities are claimed.
        let bare = cyclonedx("shop", Path::new("/p"), &whole, None, "", "0.9.0");
        assert!(!bare.contains("\"vulnerabilities\""));
    }
}
