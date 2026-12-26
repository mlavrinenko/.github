use anyhow::{Result, ensure};
use clap::{Parser, Subcommand};
use github::{Api, Github, Repository, workflows};

mod audit;
mod github;
mod protect;
mod release;
mod trust;

fn invocation() -> &'static str {
    if std::env::args_os()
        .next()
        .is_some_and(|arg| std::path::Path::new(&arg).ends_with("gh-mt"))
    {
        "gh mt"
    } else {
        env!("CARGO_PKG_NAME")
    }
}

#[derive(Parser)]
#[command(version, about, bin_name = invocation())]
struct Cli {
    #[command(subcommand)]
    command: Task,
}

#[derive(Subcommand)]
enum Task {
    /// Inspect default branches, active tag rulesets and workflows across repositories.
    Audit {
        #[arg(required = true, value_name = "OWNER/REPO")]
        repositories: Vec<String>,
        /// Include the crates-io deployment environment policy.
        #[arg(long)]
        crates: bool,
        /// Print a JSON array for automation.
        #[arg(long)]
        json: bool,
    },
    /// Plan default-branch PR checks and immutable, admin-created v* tags.
    Protect {
        #[arg(value_name = "OWNER/REPO")]
        repository: String,
        /// Require only this ci.yml job (repeatable; defaults to all jobs).
        #[arg(long, value_name = "JOB")]
        check: Vec<String>,
        /// Also allow GitHub Actions to create and approve PRs.
        #[arg(long)]
        actions_prs: bool,
        /// Create missing rulesets and verify; never replace existing rules.
        #[arg(long)]
        apply: bool,
    },
    /// Check CI and CHANGELOG.md before triggering the repository's release workflow.
    Release {
        #[arg(value_name = "OWNER/REPO")]
        repository: String,
        /// Semantic version without a v prefix or build metadata.
        version: String,
        /// Require the default branch to match this full commit SHA.
        #[arg(long)]
        sha: Option<String>,
        /// Create the remote tag at the reviewed SHA. Never move a tag.
        #[arg(long, requires = "sha")]
        apply: bool,
    },
    /// Manage crates.io publishing.
    #[command(subcommand)]
    Crates(Crates),
}

#[derive(Subcommand)]
enum Crates {
    /// Plan a Trusted Publishing binding for a published crate.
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

fn main() -> Result<()> {
    match Cli::parse().command {
        Task::Audit {
            repositories,
            crates,
            json,
        } => audit::run(&repositories, crates, json),
        Task::Protect {
            repository,
            check,
            actions_prs,
            apply,
        } => {
            let (api, repo) = Github::open(&repository)?;
            repo.writable()?;
            let branch = repo.branch(&api)?;
            let run = repo.ci(&api, &branch.commit.sha)?;
            println!(
                "{}: {} at {}",
                repo.full_name, repo.default_branch, branch.commit.sha
            );
            ensure!(
                !apply || run.status == "completed",
                "wait for all CI jobs before applying: {}",
                run.html_url
            );
            protect::configure(&api, run.id, &check, actions_prs, apply)
        }
        Task::Release {
            repository,
            version,
            sha,
            apply,
        } => {
            let (api, repo) = Github::open(&repository)?;
            release::run(&api, &repo, &version, sha.as_deref(), apply)
        }
        Task::Crates(Crates::Trust {
            repository,
            name,
            workflow,
            apply,
        }) => {
            let (api, repo) = Github::open(&repository)?;
            repo.writable()?;
            let report = trust::Report {
                repo,
                workflows: workflows(&api)?,
                tags_only: trust::tags_only(&api)?,
            };
            trust::configure(report, name, workflow, apply)
        }
    }
}
