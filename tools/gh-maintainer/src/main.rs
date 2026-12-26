use anyhow::Result;
use clap::{Parser, Subcommand};
use github::{Api, Github, Repository, workflows};

mod audit;
mod environment;
mod github;
mod policy;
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
    #[command(mut_arg("tags", |arg| arg.requires("environment")))]
    Audit {
        #[arg(required = true, value_name = "OWNER/REPO")]
        repositories: Vec<String>,
        #[command(flatten)]
        policy: policy::Options,
        /// Compatibility alias for --preset rust.
        #[arg(long, conflicts_with_all = ["preset", "tags", "environment"])]
        crates: bool,
        /// Print a JSON array for automation.
        #[arg(long)]
        json: bool,
    },
    /// Protect the default branch and release tags. Direct pushes remain allowed by default.
    Protect {
        #[arg(value_name = "OWNER/REPO")]
        repository: String,
        #[command(flatten)]
        policy: policy::Options,
        /// Also require PRs, resolved threads and up-to-date ci.yml checks.
        #[arg(long)]
        require_pr: bool,
        /// Require only this ci.yml job (repeatable; defaults to all jobs).
        #[arg(long, value_name = "JOB", requires = "require_pr")]
        check: Vec<String>,
        /// Also allow GitHub Actions to create and approve PRs.
        #[arg(long)]
        actions_prs: bool,
        /// Apply and verify missing protections; never replace conflicting rules.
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
            policy,
            crates,
            json,
        } => {
            let policy = if crates {
                policy::RUST
            } else {
                policy.resolve()?
            };
            audit::run(&repositories, policy, json)
        }
        Task::Protect {
            repository,
            policy,
            require_pr,
            check,
            actions_prs,
            apply,
        } => {
            let policy = policy.resolve()?;
            let (api, repo) = Github::open(&repository)?;
            repo.writable()?;
            println!(
                "{}: {} (release tags: {})",
                repo.full_name, repo.default_branch, policy.tags
            );
            let run = if require_pr {
                let branch = repo.branch(&api)?;
                Some(repo.ci(&api, &branch.commit.sha)?)
            } else {
                None
            };
            protect::configure(&api, policy, run.as_ref(), &check, actions_prs, apply)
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
