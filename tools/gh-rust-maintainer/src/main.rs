use anyhow::{Context, Result, ensure};
use clap::{Parser, Subcommand};
use serde::Deserialize;
use std::process::Command;

mod trust;

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    command: Task,
}

#[derive(Subcommand)]
enum Task {
    /// Report deployment policy and workflow filenames, without reading secret values.
    Audit {
        #[arg(required = true, value_name = "OWNER/REPO")]
        repositories: Vec<String>,
    },
    /// Plan a crates.io Trusted Publishing binding for a published crate.
    Trust {
        #[arg(value_name = "OWNER/REPO")]
        repository: String,
        #[arg(value_name = "CRATE")]
        name: String,
        #[arg(long, default_value = "release.yml")]
        workflow: String,
        /// Read a management token from piped stdin and create the binding if missing.
        #[arg(long)]
        apply: bool,
    },
}

fn valid_name(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".-_".contains(&c))
}

fn github<T: serde::de::DeserializeOwned>(repo: &str, suffix: &str) -> Result<T> {
    let path = format!("repos/{repo}{suffix}");
    let output = Command::new("gh")
        .args(["api", "--hostname", "github.com", &path])
        .output()
        .context("run gh api")?;
    ensure!(
        output.status.success(),
        "GitHub could not read {path}: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(serde_json::from_slice(&output.stdout)?)
}

#[derive(Deserialize)]
struct Repository {
    full_name: String,
    private: bool,
    fork: bool,
}
#[derive(Deserialize)]
struct Environments {
    environments: Vec<Environment>,
}
#[derive(Deserialize)]
struct Environment {
    name: String,
    deployment_branch_policy: Option<Policy>,
}
#[derive(Deserialize)]
struct Policy {
    custom_branch_policies: bool,
}
#[derive(Deserialize)]
struct Policies {
    branch_policies: Vec<RefPolicy>,
    total_count: usize,
}
#[derive(Deserialize)]
struct RefPolicy {
    name: String,
    r#type: String,
}
#[derive(Deserialize)]
struct Workflows {
    workflows: Vec<Workflow>,
}
#[derive(Deserialize)]
struct Workflow {
    path: String,
    state: String,
}

struct Report {
    repo: Repository,
    workflows: Vec<String>,
    tags_only: bool,
}

impl Report {
    fn inspect(input: &str) -> Result<Self> {
        ensure!(
            input
                .split_once('/')
                .is_some_and(|(o, r)| valid_name(o) && valid_name(r)),
            "expected OWNER/REPO"
        );
        let repo: Repository = github(input, "")?;
        ensure!(
            repo.full_name.eq_ignore_ascii_case(input),
            "repository renamed to {}; retry explicitly",
            repo.full_name
        );
        let environments: Environments = github(input, "/environments?per_page=100")?;
        let custom = environments.environments.iter().any(|e| {
            e.name == "crates-io"
                && e.deployment_branch_policy
                    .as_ref()
                    .is_some_and(|p| p.custom_branch_policies)
        });
        let tags_only = if custom {
            let refs: Policies = github(
                input,
                "/environments/crates-io/deployment-branch-policies?per_page=100",
            )?;
            refs.total_count == 1
                && matches!(&refs.branch_policies[..], [p] if p.r#type == "tag" && p.name == "v*")
        } else {
            false
        };
        let data: Workflows = github(input, "/actions/workflows?per_page=100")?;
        let workflows = data
            .workflows
            .into_iter()
            .filter(|w| w.state == "active")
            .filter_map(|w| w.path.strip_prefix(".github/workflows/").map(str::to_owned))
            .collect();
        Ok(Self {
            repo,
            workflows,
            tags_only,
        })
    }
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Task::Audit { repositories } => {
            let mut failed = false;
            for input in repositories {
                match Report::inspect(&input) {
                    Ok(r) => println!(
                        "{}\t{}\tcrates-io: {}\t{}",
                        r.repo.full_name,
                        if r.repo.private {
                            "private"
                        } else if r.repo.fork {
                            "fork"
                        } else {
                            "public"
                        },
                        if r.tags_only {
                            "v* tags only"
                        } else {
                            "review deployment rules"
                        },
                        r.workflows.join(", ")
                    ),
                    Err(e) => {
                        failed = true;
                        eprintln!("{input}: {e:#}");
                    }
                }
            }
            ensure!(!failed, "some repositories could not be inspected");
            Ok(())
        }
        Task::Trust {
            repository,
            name,
            workflow,
            apply,
        } => trust::configure(Report::inspect(&repository)?, name, workflow, apply),
    }
}
