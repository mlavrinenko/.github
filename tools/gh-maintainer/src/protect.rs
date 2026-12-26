use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::collections::BTreeSet;

const ACTIONS: &str = "/actions/permissions/workflow";

fn rulesets(checks: &[String]) -> Vec<Value> {
    let ruleset = |name: &str, target: &str, reference: &str, rules: Vec<Value>, bypass| {
        json!({
            "name": name,
            "target": target,
            "enforcement": "active",
            "bypass_actors": bypass,
            "conditions": {"ref_name": {"include": [reference], "exclude": []}},
            "rules": rules,
        })
    };
    vec![
        // The admin bypass for creation must never apply to updates or deletions.
        ruleset(
            "Immutable release tags",
            "tag",
            "refs/tags/v*",
            vec![json!({"type":"update"}), json!({"type":"deletion"})],
            json!([]),
        ),
        ruleset(
            "Admin release tags",
            "tag",
            "refs/tags/v*",
            vec![json!({"type":"creation"})],
            json!([{"actor_type":"RepositoryRole","actor_id":5,"bypass_mode":"always"}]),
        ),
        ruleset(
            "Default branch CI",
            "branch",
            "~DEFAULT_BRANCH",
            vec![
                json!({"type":"deletion"}),
                json!({"type":"non_fast_forward"}),
                json!({"type":"pull_request","parameters":{
                    "required_approving_review_count":0,
                    "require_code_owner_review":false,
                    "dismiss_stale_reviews_on_push":false,
                    "require_last_push_approval":false,
                    "required_review_thread_resolution":true
                }}),
                json!({"type":"required_status_checks","parameters":{
                    "strict_required_status_checks_policy":true,
                    "required_status_checks":checks.iter().map(|name| json!({
                        "context":name,
                        "integration_id":15368
                    })).collect::<Vec<_>>()
                }}),
            ],
            json!([]),
        ),
    ]
}

// Expected arrays are treated as unordered sets: GitHub may reorder rules/checks.
fn matches(actual: &Value, expected: &Value) -> bool {
    match expected {
        Value::Object(expected) => actual.as_object().is_some_and(|actual| {
            expected
                .iter()
                .all(|(key, value)| actual.get(key).is_some_and(|got| matches(got, value)))
        }),
        Value::Array(expected) => actual.as_array().is_some_and(|actual| {
            actual.len() == expected.len()
                && expected
                    .iter()
                    .all(|item| actual.iter().any(|got| matches(got, item)))
        }),
        _ => actual == expected,
    }
}

pub(super) fn configure(
    api: &impl crate::Api,
    run: &crate::github::Run,
    checks: &[String],
    actions_prs: bool,
    apply: bool,
) -> Result<()> {
    // A queued rerun can report a partial job list even when total_count matches.
    ensure!(
        run.status == "completed",
        "wait for all CI jobs before planning protections: {}",
        run.html_url
    );
    let jobs_path = format!("/actions/runs/{}/jobs?per_page=100", run.id);
    let jobs = api.get(&jobs_path).context("read CI run jobs")?;
    let job_list = jobs["jobs"].as_array().context("missing CI jobs")?;
    let total = jobs["total_count"]
        .as_u64()
        .context("missing CI job count")?;
    ensure!(
        job_list.len() as u64 == total,
        "incomplete CI jobs; inspect the run manually"
    );
    ensure!(!job_list.is_empty(), "CI run has no jobs");
    let mut names = BTreeSet::new();
    for job in job_list {
        let name = job["name"].as_str().context("missing CI job name")?;
        ensure!(
            !name.trim().is_empty() && names.insert(name),
            "empty or duplicate CI job: {name:?}"
        );
    }
    for check in checks {
        ensure!(
            names.contains(check.as_str()),
            "not a job in this CI run: {check}"
        );
    }
    let selected: Vec<_> = names
        .into_iter()
        .filter(|name| checks.is_empty() || checks.iter().any(|c| c == name))
        .map(str::to_owned)
        .collect();

    let listed = api
        .get("/rulesets?per_page=100")
        .context("list repository rulesets")?;
    let listed = listed.as_array().context("invalid rulesets response")?;
    ensure!(
        listed.len() < 100,
        "review repository rulesets manually (100 or more)"
    );
    let specs = rulesets(&selected);
    let mut missing = Vec::new();
    for spec in specs {
        let name = spec["name"].as_str().context("ruleset without name")?;
        let found: Vec<_> = listed
            .iter()
            .filter(|rule| rule["name"].as_str() == Some(name))
            .collect();
        match found.as_slice() {
            [] => missing.push(spec),
            [rule] => {
                let id = rule["id"]
                    .as_u64()
                    .with_context(|| format!("ruleset {name} has no id"))?;
                let current = api
                    .get(&format!("/rulesets/{id}"))
                    .with_context(|| format!("read ruleset {name}"))?;
                ensure!(matches(&current, &spec), "conflicting ruleset: {name}");
            }
            _ => anyhow::bail!("conflicting duplicate rulesets named {name}"),
        }
    }

    let mut permission = None;
    if actions_prs {
        let current = api
            .get(ACTIONS)
            .context("read Actions workflow permissions")?;
        if !current["can_approve_pull_request_reviews"]
            .as_bool()
            .context("missing Actions PR permission")?
        {
            let default = current["default_workflow_permissions"]
                .as_str()
                .context("missing default workflow permission")?;
            permission = Some(
                json!({"default_workflow_permissions":default,"can_approve_pull_request_reviews":true}),
            );
        }
    }
    println!("Required Actions checks: {}", selected.join(", "));
    for spec in &missing {
        println!("Create: {}", spec["name"].as_str().unwrap_or("(unnamed)"));
    }
    if missing.is_empty() && permission.is_none() {
        println!("Already configured; no changes needed.");
        return Ok(());
    }
    if permission.is_some() {
        println!("Enable Actions PR creation and approval");
    }
    if !apply {
        println!("Plan only; no changes made");
        return Ok(());
    }

    for spec in missing {
        let name = spec["name"].as_str().context("ruleset without name")?;
        let created = api
            .request("POST", "/rulesets", Some(&spec))
            .with_context(|| format!("create ruleset {name}"))?;
        let id = created["id"]
            .as_u64()
            .with_context(|| format!("created ruleset {name} has no id"))?;
        let verified = api
            .get(&format!("/rulesets/{id}"))
            .with_context(|| format!("verify ruleset {name}"))?;
        ensure!(matches(&verified, &spec), "verify ruleset: {name}");
    }
    if let Some(permission) = permission {
        api.request("PUT", ACTIONS, Some(&permission))
            .context("enable Actions PR approval")?;
        ensure!(
            matches(&api.get(ACTIONS)?, &permission),
            "verify Actions PR permissions"
        );
    }
    println!("Verified");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[derive(Default)]
    struct State {
        rules: Vec<Value>,
        writes: usize,
        jobs_total: u64,
        permissions: Value,
    }

    struct Mock(RefCell<State>);

    impl Default for Mock {
        fn default() -> Self {
            Self(RefCell::new(State {
                jobs_total: 2,
                permissions: json!({
                    "default_workflow_permissions":"read",
                    "can_approve_pull_request_reviews":false
                }),
                ..State::default()
            }))
        }
    }

    impl crate::Api for Mock {
        fn request(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value> {
            let mut state = self.0.borrow_mut();
            if method == "GET" {
                if path.starts_with("/actions/runs/42/jobs") {
                    return Ok(json!({
                        "jobs":[{"name":"Linux"},{"name":"macOS"}],
                        "total_count":state.jobs_total
                    }));
                }
                if path == "/rulesets?per_page=100" {
                    return Ok(Value::Array(state.rules.clone()));
                }
                if let Some(id) = path.strip_prefix("/rulesets/") {
                    return Ok(state.rules[id.parse::<usize>()?].clone());
                }
                if path == "/actions/permissions/workflow" {
                    return Ok(state.permissions.clone());
                }
                return Err(anyhow::anyhow!("unexpected GET {path}"));
            }
            state.writes += 1;
            match (method, path) {
                ("POST", "/rulesets") => {
                    let mut created = body.context("missing ruleset body")?.clone();
                    created["id"] = json!(state.rules.len());
                    state.rules.push(created.clone());
                    Ok(created)
                }
                ("PUT", "/actions/permissions/workflow") => {
                    state.permissions = body.context("missing permission body")?.clone();
                    Ok(Value::Null)
                }
                _ => Err(anyhow::anyhow!("unexpected {method} {path}")),
            }
        }
    }

    fn run(status: &str) -> crate::github::Run {
        serde_json::from_value(json!({
            "id":42, "status":status, "html_url":"https://github.com/o/r/actions/runs/42",
            "head_sha":"a".repeat(40), "head_branch":"main", "event":"push"
        }))
        .unwrap()
    }

    #[test]
    fn incomplete_runs_cannot_supply_required_checks() {
        let mock = Mock::default();
        for apply in [false, true] {
            let err = super::configure(&mock, &run("queued"), &[], false, apply).unwrap_err();
            assert!(err.to_string().contains("wait for all CI jobs"));
        }
        assert_eq!(mock.0.borrow().writes, 0);
    }

    fn configure(mock: &Mock, checks: &[&str], actions_prs: bool, apply: bool) -> Result<()> {
        let checks = checks
            .iter()
            .map(|name| (*name).to_owned())
            .collect::<Vec<_>>();
        super::configure(mock, &run("completed"), &checks, actions_prs, apply)
    }

    #[test]
    fn dry_run_then_apply_is_verified_and_idempotent() {
        let mock = Mock::default();
        configure(&mock, &[], true, false).unwrap();
        assert_eq!(mock.0.borrow().writes, 0);
        configure(&mock, &[], true, true).unwrap();
        {
            let state = mock.0.borrow();
            assert_eq!(state.writes, 4);
            assert_eq!(state.permissions["default_workflow_permissions"], "read");
            assert_eq!(state.permissions["can_approve_pull_request_reviews"], true);
            assert_eq!(state.rules.len(), 3);
            assert_eq!(state.rules[0]["bypass_actors"], json!([]));
            assert_eq!(
                state.rules[0]["rules"],
                json!([{"type":"update"},{"type":"deletion"}])
            );
            assert_eq!(state.rules[1]["rules"], json!([{"type":"creation"}]));
            assert_eq!(state.rules[1]["bypass_actors"][0]["actor_id"], 5);
            assert_eq!(state.rules[2]["bypass_actors"], json!([]));
        }
        configure(&mock, &[], true, true).unwrap();
        assert_eq!(mock.0.borrow().writes, 4);
        let state = mock.0.borrow();
        let branch = &state.rules[2];
        let rule_types: Vec<_> = branch["rules"]
            .as_array()
            .unwrap()
            .iter()
            .map(|rule| rule["type"].as_str().unwrap())
            .collect();
        assert!(rule_types.contains(&"pull_request"));
    }

    #[test]
    fn matching_ignores_rule_order_but_conflicts_prevent_all_writes() {
        let mock = Mock::default();
        configure(&mock, &[], false, true).unwrap();
        mock.0.borrow_mut().rules[2]["rules"]
            .as_array_mut()
            .unwrap()
            .reverse();
        configure(&mock, &[], false, true).unwrap();
        let before = mock.0.borrow().writes;
        let mut branch = mock.0.borrow_mut().rules.remove(2);
        branch["id"] = json!(0);
        branch["enforcement"] = json!("disabled");
        mock.0.borrow_mut().rules = vec![branch];
        assert!(configure(&mock, &[], true, true).is_err());
        assert_eq!(mock.0.borrow().writes, before);
    }

    #[test]
    fn check_selection_and_incomplete_jobs() {
        let mock = Mock::default();
        configure(&mock, &["macOS"], false, true).unwrap();
        let state = mock.0.borrow();
        let branch = &state.rules[2];
        let status = branch["rules"]
            .as_array()
            .unwrap()
            .iter()
            .find(|rule| rule["type"] == "required_status_checks")
            .unwrap();
        assert_eq!(
            status["parameters"]["required_status_checks"][0]["context"],
            "macOS"
        );
        drop(state);
        assert!(configure(&mock, &["unknown"], false, true).is_err());
        mock.0.borrow_mut().jobs_total = 3;
        assert!(configure(&mock, &[], false, true).is_err());
    }
}
