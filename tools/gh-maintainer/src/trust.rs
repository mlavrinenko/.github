use super::{Api, Repository, valid_name};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::io::{self, IsTerminal, Write};
use std::process::{Command, Stdio};

const CONFIGS: &str = "trusted_publishing/github_configs";

pub(super) struct Report {
    pub repo: Repository,
    pub workflows: Vec<String>,
    pub tags_only: bool,
}

pub(super) fn tags_only(api: &impl Api) -> Result<bool> {
    let page = api.get("/environments?per_page=100")?;
    let environments = page["environments"]
        .as_array()
        .context("missing environments")?;
    if !environments.iter().any(|e| {
        e["name"] == "crates-io" && e["deployment_branch_policy"]["custom_branch_policies"] == true
    }) {
        return Ok(false);
    }
    let refs = api.get("/environments/crates-io/deployment-branch-policies?per_page=100")?;
    let policies = refs["branch_policies"]
        .as_array()
        .context("missing deployment policies")?;
    Ok(refs["total_count"] == 1
        && matches!(policies.as_slice(), [p] if p["type"] == "tag" && p["name"] == "v*"))
}

#[derive(Debug, Deserialize, Serialize, PartialEq)]
struct Binding {
    #[serde(rename = "crate")]
    name: String,
    repository_owner: String,
    repository_name: String,
    workflow_filename: String,
    environment: Option<String>,
}

#[derive(Deserialize)]
struct Configs {
    github_configs: Vec<Binding>,
}

impl Binding {
    fn new(report: &Report, name: String, workflow: String) -> Result<Self> {
        ensure!(
            valid_name(&name) && !name.contains('.'),
            "invalid crate name"
        );
        ensure!(
            valid_name(&workflow) && (workflow.ends_with(".yml") || workflow.ends_with(".yaml")),
            "invalid workflow filename"
        );
        ensure!(
            !report.repo.private && !report.repo.fork,
            "expected a public, non-fork GitHub repository"
        );
        ensure!(
            report.workflows.contains(&workflow),
            "no active {workflow} in the caller repository"
        );
        let (owner, repo) = report
            .repo
            .full_name
            .split_once('/')
            .context("invalid canonical repository")?;
        Ok(Self {
            name,
            repository_owner: owner.into(),
            repository_name: repo.into(),
            workflow_filename: workflow,
            environment: Some("crates-io".into()),
        })
    }

    fn missing(&self, configs: &Configs) -> Result<bool> {
        if configs.github_configs.contains(self) {
            return Ok(false);
        }
        ensure!(
            configs.github_configs.is_empty(),
            "different Trusted Publishing configuration already exists; review it on crates.io"
        );
        Ok(true)
    }
}

// No redirects, curl configuration, command-line token or generic HTTP endpoint.
// A management credential must never be passed along to GitHub or Actions.
fn crates<T: serde::de::DeserializeOwned>(
    path: &str,
    token: Option<&str>,
    body: Option<&str>,
) -> Result<T> {
    let mut cmd = Command::new("curl");
    cmd.args([
        "--disable",
        "--silent",
        "--show-error",
        "--fail",
        "--max-time",
        "30",
        "--user-agent",
        concat!(
            env!("CARGO_PKG_NAME"),
            " (",
            env!("CARGO_PKG_REPOSITORY"),
            ")"
        ),
        &format!("https://crates.io/api/v1/{path}"),
    ]);
    if token.is_some() {
        cmd.args(["--header", "@-"]);
    }
    if let Some(data) = body {
        cmd.args([
            "--header",
            "Content-Type: application/json",
            "--data-binary",
            data,
        ]);
    }
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .context("run curl")?;
    if let Some(token) = token {
        writeln!(
            child.stdin.take().context("curl stdin")?,
            "Authorization: {token}"
        )?;
    }
    let output = child.wait_with_output()?;
    ensure!(output.status.success(), "crates.io request failed: {path}");
    Ok(serde_json::from_slice(&output.stdout)?)
}

pub(super) fn configure(report: Report, name: String, workflow: String, apply: bool) -> Result<()> {
    let binding = Binding::new(&report, name, workflow)?;
    let metadata: serde_json::Value = crates(&format!("crates/{}", binding.name), None, None)?;
    let expected = format!("https://github.com/{}", report.repo.full_name);
    let source = metadata["crate"]["repository"]
        .as_str()
        .context("missing crate repository")?;
    ensure!(
        source
            .trim_end_matches('/')
            .trim_end_matches(".git")
            .eq_ignore_ascii_case(&expected),
        "crate repository does not match {expected}"
    );
    let request = serde_json::json!({"github_config": &binding});
    println!("{}", serde_json::to_string_pretty(&request)?);
    ensure!(
        report.tags_only,
        "restrict the crates-io environment to the single tag pattern v* first"
    );
    if !apply {
        println!("Plan only. No management token read and no configuration changed.");
        return Ok(());
    }
    ensure!(
        !io::stdin().is_terminal(),
        "pipe a scoped Trusted Publishing management token via stdin"
    );
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    let token = line.trim();
    ensure!(
        !token.is_empty() && token.bytes().all(|c| c.is_ascii_graphic()),
        "invalid token input"
    );
    let list = || {
        crates::<Configs>(
            &format!("{CONFIGS}?crate={}", binding.name),
            Some(token),
            None,
        )
    };
    if binding.missing(&list()?)? {
        let _: serde_json::Value = crates(CONFIGS, Some(token), Some(&request.to_string()))?;
        ensure!(
            !binding.missing(&list()?)?,
            "binding not visible after creation; check crates.io"
        );
    }
    println!("Binding verified. Remove and revoke any bootstrap token when no longer needed.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Repository;

    fn report() -> Report {
        Report {
            repo: Repository {
                full_name: "another-owner/project".into(),
                private: false,
                fork: false,
                archived: false,
                default_branch: "main".into(),
            },
            tags_only: true,
            workflows: vec!["release.yml".into()],
        }
    }

    #[test]
    fn idempotent_exact_binding_only() {
        let binding = Binding::new(&report(), "project-cli".into(), "release.yml".into()).unwrap();
        let serialized = serde_json::to_value(&binding).unwrap();
        assert_eq!(serialized["crate"], "project-cli");
        assert_eq!(serialized["repository_owner"], "another-owner");
        let mut configs = Configs {
            github_configs: vec![],
        };
        assert!(binding.missing(&configs).unwrap());
        configs
            .github_configs
            .push(serde_json::from_value(serialized).unwrap());
        assert!(!binding.missing(&configs).unwrap());
        configs.github_configs[0].environment = None;
        assert!(binding.missing(&configs).is_err());
    }

    #[test]
    fn refuses_unsafe_or_unavailable_callers() {
        for (name, workflow) in [
            ("../other", "release.yml"),
            ("project", "ci.yml"),
            ("foo?bar", "release.yml"),
        ] {
            assert!(Binding::new(&report(), name.into(), workflow.into()).is_err());
        }
        let mut r = report();
        r.repo.private = true;
        assert!(Binding::new(&r, "project".into(), "release.yml".into()).is_err());
    }
}
