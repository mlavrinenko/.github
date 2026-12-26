use crate::Api;
use anyhow::{Context, Result, ensure};
use serde_json::json;

#[derive(Debug, PartialEq, Eq)]
enum State {
    Missing,
    Unrestricted,
    Empty,
    Exact,
    Conflict,
}

fn inspect(api: &impl Api, name: &str, tags: &str) -> Result<State> {
    let page = api.get("/environments?per_page=100")?;
    let environments = page["environments"]
        .as_array()
        .context("missing environments")?;
    ensure!(
        page["total_count"] == environments.len(),
        "incomplete environment list"
    );
    let Some(env) = environments.iter().find(|e| {
        e["name"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case(name))
    }) else {
        return Ok(State::Missing);
    };
    let policy = env
        .get("deployment_branch_policy")
        .context("missing deployment policy field")?;
    if policy.is_null() {
        // Updating an environment can reset omitted reviewers or timers.
        return Ok(if env["protection_rules"] == json!([]) {
            State::Unrestricted
        } else {
            State::Conflict
        });
    }
    if policy["custom_branch_policies"] != true || policy["protected_branches"] != false {
        return Ok(State::Conflict);
    }
    let refs = api.get(&format!(
        "/environments/{name}/deployment-branch-policies?per_page=100"
    ))?;
    let policies = refs["branch_policies"]
        .as_array()
        .context("missing deployment policies")?;
    ensure!(
        refs["total_count"] == policies.len(),
        "incomplete deployment policy list"
    );
    Ok(match policies.as_slice() {
        [] => State::Empty,
        [p] if p["type"] == "tag" && p["name"] == tags => State::Exact,
        _ => State::Conflict,
    })
}

pub(super) fn tags_only(api: &impl Api, name: &str, tags: &str) -> Result<bool> {
    Ok(inspect(api, name, tags)? == State::Exact)
}

pub(super) struct Plan<'a> {
    name: &'a str,
    tags: &'a str,
    before: State,
}

impl<'a> Plan<'a> {
    pub fn new(api: &impl Api, name: &'a str, tags: &'a str) -> Result<Option<Self>> {
        let before = inspect(api, name, tags)?;
        match before {
            State::Exact => return Ok(None),
            State::Conflict => {
                anyhow::bail!("conflicting protections for environment {name}; review manually")
            }
            State::Missing => println!("Create environment: {name}"),
            State::Unrestricted => println!("Enable custom deployment rules: {name}"),
            State::Empty => {}
        }
        println!("Restrict environment {name} to tags: {tags}");
        Ok(Some(Self { name, tags, before }))
    }

    pub fn apply(self, api: &impl Api) -> Result<()> {
        let Self { name, tags, before } = self;
        ensure!(
            inspect(api, name, tags)? == before,
            "environment {name} changed; re-run the preview"
        );
        let path = format!("/environments/{name}");
        if before != State::Empty {
            api.request(
                "PUT",
                &path,
                Some(&json!({"deployment_branch_policy":{
                    "protected_branches":false, "custom_branch_policies":true
                }})),
            )
            .with_context(|| format!("enable deployment rules for {name}"))?;
            ensure!(
                inspect(api, name, tags)? == State::Empty,
                "expected empty custom deployment policy for {name}"
            );
        }
        api.request(
            "POST",
            &format!("{path}/deployment-branch-policies"),
            Some(&json!({"type":"tag","name":tags})),
        )
        .with_context(|| format!("restrict {name} to tags matching {tags}"))?;
        ensure!(
            tags_only(api, name, tags)?,
            "verify deployment policy for {name}"
        );
        Ok(())
    }
}
