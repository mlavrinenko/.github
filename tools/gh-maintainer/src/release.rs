use crate::{Api, Repository, workflows};
use anyhow::{Context, Result, ensure};
use semver::Version;
use serde_json::json;

fn check_notes(text: &str, version: &Version) -> Result<()> {
    let mut lines = text.lines();
    let title = format!("[{version}]");
    let heading = lines
        .by_ref()
        .filter_map(|line| line.strip_prefix("## "))
        .find(|h| h.trim() != "[Unreleased]")
        .context("no version in CHANGELOG.md")?;
    ensure!(
        heading.split_whitespace().next() == Some(&title),
        "expected ## {title} first in CHANGELOG.md, found ## {heading}"
    );
    ensure!(
        lines
            .take_while(|line| !line.starts_with("## "))
            .any(|line| !line.trim().is_empty()),
        "empty release notes for {title}"
    );
    Ok(())
}

pub(super) fn run(
    api: &impl Api,
    repo: &Repository,
    version: &str,
    expected: Option<&str>,
    apply: bool,
) -> Result<()> {
    repo.writable()?;
    let version = Version::parse(version).context("expected a version such as 0.1.0")?;
    ensure!(
        version.build.is_empty(),
        "release versions cannot contain build metadata"
    );
    let tag = format!("v{version}");
    let reference = format!("refs/tags/{tag}");
    let sha = repo.branch(api)?.commit.sha;
    ensure!(
        expected.is_none_or(|s| s == sha),
        "{} is at {sha}, not the requested commit",
        repo.default_branch
    );
    println!(
        "{}: {tag} -> {} at {sha}",
        repo.full_name, repo.default_branch
    );

    let refs = api.get(&format!("/git/matching-refs/tags/{tag}"))?;
    if let Some(existing) = refs
        .as_array()
        .context("invalid refs response")?
        .iter()
        .find(|r| r["ref"] == reference)
    {
        ensure!(
            existing["object"]["type"] == "commit" && existing["object"]["sha"] == sha,
            "{tag} already exists at another object; it will not be changed"
        );
        println!("Tag already exists at this commit. Check the release workflow; no changes made.");
        return Ok(());
    }
    let active = workflows(api)?;
    for workflow in ["ci.yml", "release.yml"] {
        ensure!(active.iter().any(|w| w == workflow), "no active {workflow}");
    }
    let run = repo.ci(api, &sha)?;
    ensure!(
        run.status == "completed" && run.conclusion.as_deref() == Some("success"),
        "push CI is {}: {}",
        run.conclusion.as_ref().unwrap_or(&run.status),
        run.html_url
    );
    let log = api.get(&format!("/contents/CHANGELOG.md?ref={sha}"))?;
    check_notes(log.as_str().context("missing CHANGELOG.md")?, &version)?;
    if !apply {
        println!(
            "Plan only. To trigger release.yml: {} release {} {version} --sha {sha} --apply",
            crate::invocation(),
            repo.full_name
        );
        return Ok(());
    }
    ensure!(
        repo.branch(api)?.commit.sha == sha,
        "default branch moved; review a new plan"
    );
    // Create only. A competing release must fail, never replace a tag.
    api.request(
        "POST",
        "/git/refs",
        Some(&json!({"ref":reference, "sha":sha})),
    )?;
    let created = api.get(&format!("/git/ref/tags/{tag}"))?;
    ensure!(
        created["ref"] == reference
            && created["object"]["type"] == "commit"
            && created["object"]["sha"] == sha,
        "could not verify {tag}; inspect remote refs"
    );
    println!(
        "Created {tag}. Check https://github.com/{}/actions/workflows/release.yml",
        repo.full_name
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use std::cell::Cell;

    const SHA: &str = "0123456789012345678901234567890123456789";
    const LOG: &str =
        "# Changelog\n\n## [Unreleased]\n\n## [1.0.0] - 2026-01-02\n\n- First release\n";

    struct Mock {
        branch_reads: Cell<usize>,
        moved: bool,
        ci: Value,
        tag: Cell<Option<&'static str>>,
        notes: &'static str,
        writes: Cell<usize>,
    }

    impl Default for Mock {
        fn default() -> Self {
            Self {
                branch_reads: Cell::new(0),
                moved: false,
                ci: json!({"event":"push","id":1,"head_sha":SHA,"head_branch":"trunk","status":"completed","conclusion":"success","html_url":"https://github.com/owner/tool/actions/runs/1"}),
                tag: Cell::new(None),
                notes: LOG,
                writes: Cell::new(0),
            }
        }
    }

    impl Api for Mock {
        fn request(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value> {
            let tag =
                json!({"ref":"refs/tags/v1.0.0","object":{"sha":self.tag.get(),"type":"commit"}});
            let reply = match (method, path) {
                ("GET", "/branches/trunk") => {
                    let moved = self.moved && self.branch_reads.get() > 0;
                    self.branch_reads.set(self.branch_reads.get() + 1);
                    let sha = if moved {
                        "a".repeat(40)
                    } else {
                        SHA.to_owned()
                    };
                    json!({"protected":true,"commit":{"sha":sha}})
                }
                ("GET", "/actions/workflows?per_page=100") => json!({"total_count":2,"workflows":[
                    {"path":".github/workflows/release.yml","state":"active"},
                    {"path":".github/workflows/ci.yml","state":"active"}]}),
                ("GET", "/git/matching-refs/tags/v1.0.0") if self.tag.get().is_none() => {
                    json!([{"ref":"refs/tags/v1.0.01"}])
                }
                ("GET", "/git/matching-refs/tags/v1.0.0") => json!([tag]),
                ("GET", p)
                    if p == format!(
                        "/actions/workflows/ci.yml/runs?event=push&branch=trunk&head_sha={SHA}&per_page=1"
                    ) =>
                {
                    json!({"workflow_runs":[self.ci]})
                }
                ("GET", p) if p == format!("/contents/CHANGELOG.md?ref={SHA}") => json!(self.notes),
                ("POST", "/git/refs") => {
                    assert_eq!(body, Some(&json!({"ref":"refs/tags/v1.0.0","sha":SHA})));
                    self.writes.set(self.writes.get() + 1);
                    self.tag.set(Some(SHA));
                    Value::Null
                }
                ("GET", "/git/ref/tags/v1.0.0") => tag,
                _ => panic!("unexpected {method} {path}"),
            };
            Ok(reply)
        }
    }

    fn release(api: &Mock, apply: bool) -> Result<()> {
        let repo = Repository {
            full_name: "owner/tool".into(),
            default_branch: "trunk".into(),
            archived: false,
            fork: false,
            private: false,
        };
        run(api, &repo, "1.0.0", Some(SHA), apply)
    }

    #[test]
    fn accepts_the_latest_release_with_or_without_unreleased() {
        let version = Version::new(1, 0, 0);
        for log in [
            LOG,
            "# Changelog\n\n## [1.0.0]\n\n- First release",
            "## [1.0.0]\r\n- First release",
        ] {
            check_notes(log, &version).unwrap();
        }
    }

    #[test]
    fn creates_once_after_preview() {
        let api = Mock::default();
        release(&api, false).unwrap();
        assert_eq!(api.writes.get(), 0);
        release(&api, true).unwrap();
        release(&api, true).unwrap();
        assert_eq!(api.writes.get(), 1);
    }

    #[test]
    fn refuses_unrelated_or_unsuccessful_ci() {
        for (field, value) in [
            ("head_sha", "other"),
            ("event", "pull_request"),
            ("head_branch", "other"),
            ("status", "queued"),
            ("conclusion", "failure"),
        ] {
            let mut api = Mock::default();
            api.ci[field] = json!(value);
            assert!(release(&api, true).is_err());
            assert_eq!(api.writes.get(), 0);
        }
    }

    #[test]
    fn rejects_conflicts_and_invalid_notes() {
        for api in [
            Mock {
                moved: true,
                ..Mock::default()
            },
            Mock {
                tag: Cell::new(Some("other")),
                ..Mock::default()
            },
            Mock {
                notes: "# Changelog\n## [1.0.0]\n\n## [0.1.0]\n- Previous",
                ..Mock::default()
            },
            Mock {
                notes: "# Changelog\n## [1.0.1]\n- Newer\n## [1.0.0]\n- First",
                ..Mock::default()
            },
        ] {
            assert!(release(&api, true).is_err());
            assert_eq!(api.writes.get(), 0);
        }
    }
}
