use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::Value;
use std::process::{Command, Stdio};

pub(crate) trait Api {
    fn request(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value>;

    fn get(&self, path: &str) -> Result<Value> {
        self.request("GET", path, None)
    }
}

pub(crate) struct Github(String);

impl Github {
    pub fn open(input: &str) -> Result<(Self, Repository)> {
        ensure!(
            input
                .split_once('/')
                .is_some_and(|(o, r)| crate::valid_name(o) && crate::valid_name(r)),
            "expected OWNER/REPO"
        );
        let api = Self(input.into());
        let repo: Repository = serde_json::from_value(api.get("")?)?;
        ensure!(
            repo.full_name.eq_ignore_ascii_case(input),
            "repository renamed to {}; retry explicitly",
            repo.full_name
        );
        Ok((api, repo))
    }
}

impl Api for Github {
    fn request(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value> {
        let endpoint = format!("repos/{}{path}", self.0);
        let mut cmd = Command::new("gh");
        cmd.args([
            "api",
            "--hostname",
            "github.com",
            "--method",
            method,
            &endpoint,
        ]);
        let raw = path.starts_with("/contents/");
        if raw {
            cmd.args(["--header", "Accept: application/vnd.github.raw"]);
        }
        if body.is_some() {
            cmd.args(["--input", "-"]).stdin(Stdio::piped());
        } else {
            // Never consume a piped crates.io token during GitHub preflight.
            cmd.stdin(Stdio::null());
        }
        let mut child = cmd
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("run gh api")?;
        if let Some(data) = body {
            serde_json::to_writer(child.stdin.take().context("gh stdin")?, data)?;
        }
        let output = child.wait_with_output()?;
        ensure!(
            output.status.success(),
            "{method} {endpoint}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
        if raw {
            Ok(Value::String(String::from_utf8(output.stdout)?))
        } else if output.stdout.is_empty() {
            Ok(Value::Null)
        } else {
            serde_json::from_slice(&output.stdout)
                .with_context(|| format!("invalid JSON from {endpoint}"))
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct Repository {
    pub full_name: String,
    pub private: bool,
    pub fork: bool,
    pub archived: bool,
    pub default_branch: String,
}

// A branch name is both a URL path segment and a query value, not a local ref.
fn encode(name: &str) -> String {
    let mut result = String::new();
    for b in name.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            result.push(b as char);
        } else {
            result.push_str(&format!("%{b:02X}"));
        }
    }
    result
}

#[derive(Deserialize)]
pub(crate) struct Branch {
    pub protected: bool,
    pub commit: Commit,
}

#[derive(Deserialize)]
pub(crate) struct Commit {
    pub sha: String,
}

#[derive(Deserialize)]
pub(crate) struct Run {
    pub id: u64,
    pub status: String,
    pub conclusion: Option<String>,
    pub html_url: String,
    head_sha: String,
    head_branch: String,
    event: String,
}

impl Repository {
    pub fn writable(&self) -> Result<()> {
        ensure!(
            !self.archived && !self.fork,
            "refuse archived or forked repository: {}",
            self.full_name
        );
        Ok(())
    }

    pub fn branch(&self, api: &impl Api) -> Result<Branch> {
        let branch: Branch = serde_json::from_value(
            api.get(&format!("/branches/{}", encode(&self.default_branch)))?,
        )?;
        let sha = &branch.commit.sha;
        ensure!(
            sha.len() == 40 && sha.bytes().all(|b| b.is_ascii_hexdigit()),
            "invalid commit SHA"
        );
        Ok(branch)
    }

    pub fn ci(&self, api: &impl Api, sha: &str) -> Result<Run> {
        let path = format!(
            "/actions/workflows/ci.yml/runs?event=push&branch={}&head_sha={sha}&per_page=1",
            encode(&self.default_branch)
        );
        let response = api.get(&path)?;
        let latest = response["workflow_runs"]
            .get(0)
            .with_context(|| format!("no ci.yml push run on {} at {sha}", self.default_branch))?;
        let run: Run = serde_json::from_value(latest.clone())?;
        ensure!(
            run.event == "push" && run.head_branch == self.default_branch && run.head_sha == sha,
            "CI run does not match the default branch commit"
        );
        Ok(run)
    }
}

pub(crate) fn workflows(api: &impl Api) -> Result<Vec<String>> {
    #[derive(Deserialize)]
    struct Workflow {
        path: String,
        state: String,
    }
    #[derive(Deserialize)]
    struct Page {
        workflows: Vec<Workflow>,
        total_count: usize,
    }
    let page: Page = serde_json::from_value(api.get("/actions/workflows?per_page=100")?)?;
    ensure!(
        page.workflows.len() == page.total_count,
        "incomplete workflow list (over 100 workflows)"
    );
    Ok(page
        .workflows
        .into_iter()
        .filter(|w| w.state == "active")
        .filter_map(|w| w.path.strip_prefix(".github/workflows/").map(str::to_owned))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn require_reviewed_sha_before_tag_creation() {
        use clap::Parser;
        let args = ["gh-maintainer", "release", "owner/repo", "1.0.0"];
        assert!(crate::Cli::try_parse_from(args).is_ok());
        assert!(crate::Cli::try_parse_from(args.into_iter().chain(["--apply"])).is_err());
        assert!(
            crate::Cli::try_parse_from(args.into_iter().chain([
                "--sha",
                &"a".repeat(40),
                "--apply"
            ]))
            .is_ok()
        );
    }

    #[test]
    fn encode_branch() {
        assert_eq!(encode("dev/a+b&c"), "dev%2Fa%2Bb%26c");
    }

    #[test]
    fn invalid_inputs_never_reach_gh() {
        for input in ["no-owner", "a/b/c", "owner/..", "o/r?alt=1", "owner/"] {
            assert!(Github::open(input).is_err());
        }
    }
}
