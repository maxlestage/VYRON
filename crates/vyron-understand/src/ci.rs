//! The files that say what the continuous integration of a project runs, for
//! every service VYRON knows: one list, for all that has to know them.
//!
//! Visual Pipeline [reads](crate::pipeline::read) the ones marked so, and the
//! agent asks before it changes any of them: what they hold runs far from
//! here, often with the secrets of the project. A service added to Visual
//! Pipeline is added to this list, so its files are protected too.

use crate::pipeline::{self, Provider};
use std::path::Path;

/// A service of continuous integration, and where its files are.
#[derive(Debug, Clone, Copy)]
pub struct Service {
    /// Its name.
    pub name: &'static str,
    /// The files that hold its pipeline, by their name, in any folder; a `*`
    /// stands for anything.
    pub files: &'static [&'static str],
    /// The folders that hold it, whole.
    pub folders: &'static [&'static str],
    /// The folders whose code it runs, by its rules or by custom.
    pub helpers: &'static [&'static str],
    /// How Visual Pipeline reads it; none when it does not.
    pub read_as: Option<Provider>,
}

/// A service Visual Pipeline does not read.
const fn unread(
    name: &'static str,
    files: &'static [&'static str],
    folders: &'static [&'static str],
) -> Service {
    Service {
        name,
        files,
        folders,
        helpers: &[],
        read_as: None,
    }
}

/// The services, those Visual Pipeline reads first.
pub const SERVICES: &[Service] = &[
    Service {
        name: "GitHub Actions",
        // An action written in the project, wherever it is kept.
        files: &["action.yml", "action.yaml"],
        folders: &[".github/workflows"],
        helpers: &[".github/actions", ".github/scripts"],
        read_as: Some(Provider::Actions),
    },
    Service {
        name: "Forgejo Actions",
        files: &[],
        folders: &[".forgejo/workflows"],
        helpers: &[".forgejo/actions", ".forgejo/scripts"],
        read_as: Some(Provider::Actions),
    },
    Service {
        name: "Gitea Actions",
        files: &[],
        folders: &[".gitea/workflows"],
        helpers: &[".gitea/actions", ".gitea/scripts"],
        read_as: Some(Provider::Actions),
    },
    Service {
        name: "GitLab CI",
        files: &[".gitlab-ci.yml", "*.gitlab-ci.yml"],
        folders: &[],
        helpers: &[".gitlab/ci"],
        read_as: Some(Provider::GitLab),
    },
    unread(
        "Woodpecker",
        &[".woodpecker.yml", ".woodpecker.yaml"],
        &[".woodpecker"],
    ),
    unread(
        "Drone",
        &[".drone.yml", ".drone.yaml", ".drone.jsonnet", ".drone.star"],
        &[],
    ),
    unread("CircleCI", &[], &[".circleci"]),
    unread("Travis CI", &[".travis.yml"], &[]),
    unread(
        "Jenkins",
        &["jenkinsfile", "jenkinsfile.*", "*.jenkinsfile"],
        &[],
    ),
    unread(
        "Azure Pipelines",
        &[
            "azure-pipelines*.yml",
            "azure-pipelines*.yaml",
            ".azure-pipelines.yml",
        ],
        &[".azure-pipelines", ".azuredevops", ".azure/pipelines"],
    ),
    unread("Bitbucket Pipelines", &["bitbucket-pipelines.yml"], &[]),
    unread("AppVeyor", &["appveyor.yml", ".appveyor.yml"], &[]),
    unread("Buildkite", &["buildkite.yml"], &[".buildkite"]),
    unread(
        "Cirrus CI",
        &[".cirrus.yml", ".cirrus.yaml", ".cirrus.star"],
        &[],
    ),
    unread("Semaphore", &[], &[".semaphore"]),
    unread("TeamCity", &[], &[".teamcity"]),
    unread("SourceHut builds", &[".build.yml"], &[".builds"]),
    unread("OneDev", &[".onedev-buildspec.yml"], &[]),
    unread("Zuul", &["zuul.yaml", ".zuul.yaml"], &["zuul.d", ".zuul.d"]),
    unread("Tekton", &[], &[".tekton"]),
    unread("Vela", &[".vela.yml", ".vela.yaml"], &[]),
    unread("Harness", &[], &[".harness"]),
    unread(
        "Google Cloud Build",
        &["cloudbuild.yaml", "cloudbuild.yml", "cloudbuild.json"],
        &[],
    ),
    unread("AWS CodeBuild", &["buildspec.yml", "buildspec.yaml"], &[]),
    unread("Codemagic", &["codemagic.yaml"], &[]),
    unread("Bitrise", &["bitrise.yml"], &[]),
];

/// A path as any system may open it: with `/`, in lower case, and each name
/// without what Windows leaves out (the points and spaces at its end, what
/// follows a `:`) nor the characters macOS does not see. Two spellings of one
/// file give the same text; that two files of Linux may too only makes VYRON
/// ask once more.
pub fn spelled(path: &str) -> String {
    let name = |name: &str| -> String {
        let seen: String = name
            .chars()
            .filter(|c| {
                !matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
                    | '\u{2060}'..='\u{206f}' | '\u{feff}')
            })
            .collect();
        let seen = seen.split(':').next().unwrap_or_default();
        // Upper case first: a letter such as `ſ` has another lower case
        // than the `s` it opens.
        seen.trim_end_matches(['.', ' '])
            .to_uppercase()
            .to_lowercase()
    };
    path.split(['/', '\\'])
        .map(name)
        .filter(|n| !n.is_empty())
        .collect::<Vec<_>>()
        .join("/")
}

/// Whether a path is a folder, or in it. Both [spelled].
fn under(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Whether a path is of a pattern: a `*` stands for anything within a name,
/// a `**` across the folders too, or for no folder at all.
pub(crate) fn matches(path: &str, pattern: &str) -> bool {
    let (path, pattern) = (path.as_bytes(), pattern.as_bytes());
    // The state of a scan: `seen[i]` when the pattern so far matches the
    // first `i` letters. A pattern is as long as the project likes.
    let mut seen = vec![false; path.len() + 1];
    seen[0] = true;
    let mut at = 0;
    while at < pattern.len() {
        let stars = pattern[at..].iter().take_while(|&&c| c == b'*').count();
        if stars == 0 {
            for i in (0..path.len()).rev() {
                seen[i + 1] = seen[i] && path[i] == pattern[at];
            }
            seen[0] = false;
            at += 1;
            continue;
        }
        at += stars;
        let folders = stars > 1;
        // `a/**/b` is also `a/b`: what stands here ends at a `/`, or is
        // nothing at the start of a name.
        if folders && pattern.get(at) == Some(&b'/') {
            at += 1;
            let mut any = false;
            for i in 0..=path.len() {
                let start = i == 0 || path[i - 1] == b'/';
                any |= seen[i];
                seen[i] = seen[i] || (any && start);
            }
            continue;
        }
        for i in 1..=path.len() {
            seen[i] = seen[i] || (seen[i - 1] && (folders || path[i - 1] != b'/'));
        }
    }
    seen[path.len()]
}

/// Whether a file of the project says what its continuous integration runs,
/// whatever the service, or is code that it runs. The path is relative to the
/// root; a project inside another one keeps its files further down.
pub fn is_ci_file(path: &str) -> bool {
    let path = spelled(path);
    let name = path.rsplit('/').next().unwrap_or(&path);
    let below = |folder: &str| {
        under(&path, folder)
            || path
                .match_indices('/')
                .any(|(at, _)| under(&path[at + 1..], folder))
    };
    SERVICES.iter().any(|s| {
        s.files.iter().any(|f| matches(name, f))
            || s.folders.iter().chain(s.helpers).any(|f| below(f))
    })
}

/// What the files of the continuous integration name in the project itself,
/// to run it: the folder of an action (`uses: ./tools/deploy`), a file
/// included (`include: - local: ci/build.yml`), as a pattern when it has a
/// `*`. Paths relative to the root, for [`is_led_to`].
pub fn leads(root: &Path) -> Vec<String> {
    let mut found: Vec<String> = pipeline::local_uses(root)
        .iter()
        // Nothing out of the project is written by the agent.
        .filter(|path| !path.split('/').any(|name| name == ".."))
        .map(|path| spelled(path))
        // The root is no answer, nor is a pattern that names nothing: every
        // file would be concerned.
        .filter(|path| path.chars().any(|c| !matches!(c, '*' | '/')))
        .collect();
    found.sort();
    found.dedup();
    found
}

/// Whether a file is one of those the [`leads`] go to, or in such a folder.
pub fn is_led_to(path: &str, leads: &[String]) -> bool {
    let path = spelled(path);
    leads.iter().any(|lead| {
        if lead.contains('*') {
            matches(&path, lead)
        } else {
            under(&path, lead)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_files_of_every_service_are_known() {
        for path in [
            ".github/workflows/ci.yml",
            ".github/workflows/reused.yaml",
            ".github/actions/setup/index.js",
            "tools/setup/action.yml",
            ".forgejo/workflows/ci.yaml",
            ".forgejo/actions/setup/run.py",
            ".gitea/workflows/ci.yml",
            ".gitlab-ci.yml",
            ".gitlab/ci/test.yml",
            "ci/deploy.gitlab-ci.yml",
            ".woodpecker.yml",
            ".woodpecker/test.yaml",
            ".drone.yml",
            ".circleci/config.yml",
            ".travis.yml",
            "Jenkinsfile",
            "ci/Jenkinsfile.release",
            "azure-pipelines.yml",
            "azure-pipelines-nightly.yml",
            "bitbucket-pipelines.yml",
            "appveyor.yml",
            ".buildkite/pipeline.yml",
            ".cirrus.yml",
            ".semaphore/semaphore.yml",
            ".teamcity/settings.kts",
            ".builds/linux.yml",
            "buildspec.yml",
            // A project kept inside another one.
            "packages/shop/.github/workflows/ci.yml",
        ] {
            assert!(is_ci_file(path), "{path}");
        }
        for path in [
            "src/main.rs",
            "README.md",
            "docs/github/workflows/how.md",
            ".github/ISSUE_TEMPLATE.md",
            ".github/workflows.md",
            "src/pipeline.yml",
            "gitlab-ci.md",
            "src/action.rs",
            "src/jenkins.rs",
        ] {
            assert!(!is_ci_file(path), "{path}");
        }
    }

    #[test]
    fn another_spelling_of_the_path_is_the_same_file() {
        for path in [
            ".GitHub/Workflows/CI.yml",
            ".github\\workflows\\ci.yml",
            ".github./workflows /ci.yml",
            ".github/workflow\u{17f}/ci.yml",
            ".git\u{200d}hub/workflows/ci.yml",
            ".github/workflows/ci.yml::$DATA",
            "JENKINSFILE",
            ".GITLAB-CI.YML.",
        ] {
            assert!(is_ci_file(path), "{path}");
        }
    }

    #[test]
    fn what_the_workflows_name_in_the_project_is_found() {
        let root = std::env::temp_dir().join(format!("vyron-ci-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(".forgejo/workflows")).unwrap();
        std::fs::write(
            root.join(".forgejo/workflows/ci.yml"),
            "jobs:\n  a:\n    steps:\n      - uses: actions/checkout@v4\n      \
             - uses: ./Tools/deploy\n      - uses: ./\n      - uses: ./../other\n",
        )
        .unwrap();
        std::fs::write(
            root.join(".gitlab-ci.yml"),
            "include:\n  - local: /ci/build.yml\n  - local: 'steps/*.yml'\n  \
             - project: nora/shared\n    file: a.yml\n",
        )
        .unwrap();
        let leads = leads(&root);
        assert_eq!(leads, ["ci/build.yml", "steps/*.yml", "tools/deploy"]);
        assert!(is_led_to("tools/deploy/dist/index.js", &leads));
        assert!(is_led_to("ci/build.yml", &leads));
        assert!(is_led_to("steps/test.yml", &leads));
        assert!(!is_led_to("tools/deploy.md", &leads));
        assert!(!is_led_to("src/main.rs", &leads));
        assert!(!is_led_to("steps/test.sh", &leads));
        assert!(!is_led_to("steps/deep/test.yml", &leads));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_pattern_leads_to_its_files_only() {
        let monorepo = ["packages/*/.gitlab-ci.yml".to_owned()];
        assert!(is_led_to("packages/shop/.gitlab-ci.yml", &monorepo));
        assert!(is_led_to("Packages\\Shop\\.gitlab-ci.yml", &monorepo));
        for path in [
            "packages/shop/src/main.ts",
            "packages/.gitlab-ci.yml",
            "packages/shop/deep/.gitlab-ci.yml",
        ] {
            assert!(!is_led_to(path, &monorepo), "{path}");
        }
        for (pattern, path, yes) in [
            ("src/**/ci.yml", "src/ci.yml", true),
            ("src/**/ci.yml", "src/a/b/ci.yml", true),
            ("src/**/ci.yml", "src/a/myci.yml", false),
            ("src/**/ci.yml", "src/a/main.rs", false),
            ("src/**.yml", "src/a/b.yml", true),
            ("src/*.yml", "src/a/b.yml", false),
            ("**/*.yml", "a.yml", true),
            ("ci/*-*.yml", "ci/a-b-c.yml", true),
            ("ci/*-*.yml", "ci/abc.yml", false),
            ("a*", "", false),
            ("*", "", true),
        ] {
            assert_eq!(matches(path, pattern), yes, "{path} of {pattern}");
        }
        // A project cannot make VYRON count for ever.
        let long = "*a".repeat(2000);
        assert!(!matches(
            &"a".repeat(4000).replace('a', "ab"),
            &format!("{long}c")
        ));
    }

    #[test]
    fn the_pipelines_a_pipeline_starts_or_includes_are_found() {
        let root = std::env::temp_dir().join(format!("vyron-ci-child-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let write = |name: &str, text: &str| {
            let file = root.join(name);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        };
        write(
            ".gitlab-ci.yml",
            "include: ci/all.yml\nchild:\n  trigger:\n    include: ci/child.yml\n\
             other:\n  trigger:\n    include:\n      - local: /ci/other.yml\n      \
             - artifact: made.yml\n        job: child\n\
             away:\n  trigger: nora/shared\n",
        );
        // Included files include others, and may go round in circles.
        write(
            "ci/all.yml",
            "include:\n  - ci/jobs/deploy.yml\n  - ci/all.yml\n  - 'ci/more/*.yml'\n",
        );
        write("ci/child.yml", "include: { local: ci/deep.yml }\n");
        write("ci/more/a.yml", "include: tools/last.yml\n");
        let leads = leads(&root);
        assert_eq!(
            leads,
            [
                "ci/all.yml",
                "ci/child.yml",
                "ci/deep.yml",
                "ci/jobs/deploy.yml",
                "ci/more/*.yml",
                "ci/other.yml",
                "tools/last.yml",
            ]
        );
        assert!(!is_led_to("made.yml", &leads));
        let _ = std::fs::remove_dir_all(&root);
    }
}
