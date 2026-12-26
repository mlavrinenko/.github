use crate::{
    Api, Github, Repository, environment,
    policy::{self, Policy},
    workflows,
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;

#[derive(Serialize)]
struct Deployment {
    environment: String,
    tags: String,
    tags_only: bool,
}

#[derive(Serialize)]
struct Audit {
    repository: String,
    private: bool,
    fork: bool,
    archived: bool,
    branch: String,
    sha: String,
    protected: bool,
    workflows: Vec<String>,
    ci: Option<String>,
    ci_url: Option<String>,
    tag_rulesets: Option<Vec<String>>,
    actions_prs: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    crates_tags_only: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    deployment: Option<Deployment>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    unavailable: Vec<String>,
}

// A reader may see the repository but not its rulesets or Actions permissions.
// Don't report permission failures as disabled protections.
fn optional<T>(result: Result<T>, unavailable: &mut Vec<String>) -> Option<T> {
    result.map_err(|e| unavailable.push(format!("{e:#}"))).ok()
}

fn inspect(api: &impl Api, repo: Repository, policy: Policy<'_>) -> Result<Audit> {
    let branch = repo.branch(api)?;
    let workflows = workflows(api)?;
    let mut unavailable = vec![];
    let run = if workflows.iter().any(|w| w == "ci.yml") {
        optional(repo.ci(api, &branch.commit.sha), &mut unavailable)
    } else {
        None
    };
    let tag_rulesets = optional(
        api.get("/rulesets?per_page=100").and_then(|data| {
            let rules = data.as_array().context("invalid rulesets response")?;
            ensure!(rules.len() < 100, "incomplete ruleset list");
            rules
                .iter()
                .filter(|r| r["target"] == "tag" && r["enforcement"] == "active")
                .map(|r| {
                    r["name"]
                        .as_str()
                        .map(str::to_owned)
                        .context("missing ruleset name")
                })
                .collect()
        }),
        &mut unavailable,
    );
    let actions_prs = optional(
        api.get("/actions/permissions/workflow").and_then(|p| {
            p["can_approve_pull_request_reviews"]
                .as_bool()
                .context("missing Actions PR permission")
        }),
        &mut unavailable,
    );
    let deployment = match policy.environment {
        Some(name) => Some(Deployment {
            environment: name.to_owned(),
            tags: policy.tags.to_owned(),
            tags_only: environment::tags_only(api, name, policy.tags)?,
        }),
        None => None,
    };
    Ok(Audit {
        repository: repo.full_name,
        private: repo.private,
        fork: repo.fork,
        archived: repo.archived,
        branch: repo.default_branch,
        protected: branch.protected,
        sha: branch.commit.sha,
        workflows,
        tag_rulesets,
        actions_prs,
        ci: run
            .as_ref()
            .map(|r| r.conclusion.as_ref().unwrap_or(&r.status).clone()),
        ci_url: run.map(|r| r.html_url),
        crates_tags_only: deployment
            .as_ref()
            .filter(|_| policy == policy::RUST)
            .map(|d| d.tags_only),
        deployment,
        unavailable,
    })
}

impl Audit {
    fn print(&self) {
        let visibility = if self.private { "private" } else { "public" };
        let state = if self.archived {
            ", archived"
        } else if self.fork {
            ", fork"
        } else {
            ""
        };
        let ci = self.ci.as_deref().unwrap_or("unknown");
        let prs = self
            .actions_prs
            .map_or("unknown", |yes| if yes { "enabled" } else { "disabled" });
        let tags = match &self.tag_rulesets {
            None => "unknown".into(),
            Some(names) if names.is_empty() => "none".into(),
            Some(names) => names.join(", "),
        };
        println!(
            "{} ({visibility}{state})  {} @ {}  CI: {ci}",
            self.repository,
            self.branch,
            &self.sha[..8]
        );
        println!(
            "  Branch protected: {}  Actions PRs: {prs}  Tag rulesets: {tags}",
            self.protected
        );
        println!("  Workflows: {}", self.workflows.join(", "));
        if let Some(d) = &self.deployment {
            println!(
                "  {} restricted to {} tags: {}",
                d.environment, d.tags, d.tags_only
            );
        }
        for reason in &self.unavailable {
            eprintln!("  Unavailable: {reason}");
        }
    }
}

pub(super) fn run(repositories: &[String], policy: Policy<'_>, json: bool) -> Result<()> {
    let mut reports = Vec::new();
    for input in repositories {
        match Github::open(input).and_then(|(api, repo)| inspect(&api, repo, policy)) {
            Ok(report) => {
                if !json {
                    report.print();
                }
                reports.push(report);
            }
            Err(e) => eprintln!("{input}: {e:#}"),
        }
    }
    if json {
        println!("{}", serde_json::to_string_pretty(&reports)?);
    }
    ensure!(
        reports.len() == repositories.len(),
        "some repositories could not be inspected"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn audit_is_read_only_and_distinguishes_denied_from_disabled() {
        struct Reader;
        impl Api for Reader {
            fn request(&self, method: &str, path: &str, _: Option<&Value>) -> Result<Value> {
                assert_eq!(method, "GET");
                Ok(match path {
                    "/branches/main" => json!({"protected":false,"commit":{"sha":"b".repeat(40)}}),
                    "/actions/workflows?per_page=100" => json!({"total_count":0,"workflows":[]}),
                    "/rulesets?per_page=100" => json!([]),
                    "/actions/permissions/workflow" => anyhow::bail!("forbidden"),
                    "/environments?per_page=100" => json!({"total_count":1,"environments":[{
                        "name":"pypi", "deployment_branch_policy":{"custom_branch_policies":true,"protected_branches":false}
                    }]}),
                    "/environments/pypi/deployment-branch-policies?per_page=100" => json!({
                        "total_count":1, "branch_policies":[{"type":"tag","name":"release/*"}]
                    }),
                    _ => panic!("unexpected call {path}"),
                })
            }
        }
        let repo = || Repository {
            full_name: "owner/test".into(),
            private: false,
            fork: false,
            archived: false,
            default_branch: "main".into(),
        };
        let report = serde_json::to_value(
            inspect(
                &Reader,
                repo(),
                policy::Options::default().resolve().unwrap(),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(report["protected"], false);
        assert_eq!(report["actions_prs"], Value::Null);
        assert_eq!(report["unavailable"], json!(["forbidden"]));
        assert!(report.get("crates_tags_only").is_none());
        assert!(report.get("deployment").is_none());
        let generic = Policy {
            tags: "release/*",
            environment: Some("pypi"),
        };
        let report = inspect(&Reader, repo(), generic).unwrap();
        assert!(report.deployment.unwrap().tags_only);
        assert_eq!(report.crates_tags_only, None);
        let report = inspect(&Reader, repo(), policy::RUST).unwrap();
        assert_eq!(report.crates_tags_only, Some(false));
    }
}
