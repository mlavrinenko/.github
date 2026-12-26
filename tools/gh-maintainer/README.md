# gh-maintainer

GitHub.com via `gh auth login`. No checkout of the target repo. **Only `--apply` writes.**

```sh
nix run github:mlavrinenko/.github/v2.1.0 -- audit owner/tool owner/library
```

## `gh mt` with Home Manager

Pin `inputs.infra.url = "github:mlavrinenko/.github/v2.1.0";` and import `infra.homeManagerModules.default` alongside `gh`. This installs both `gh mt` and `gh-maintainer`.

```sh
gh mt audit owner/tool owner/library --json
gh mt protect owner/tool --actions-prs
gh mt protect owner/tool --actions-prs --apply
gh mt release owner/tool 0.1.0
```

- `protect`: requires PRs, resolved threads and up-to-date `ci.yml` checks, not a second reviewer. Blocks force pushes and deletion. Only admins can create `v*` tags; nobody can move or delete them. Creates missing rulesets, never rewrites conflicts.
- Check that the selected jobs also run on PRs. Repeat `--check JOB` to require a subset. `--actions-prs` lets Actions create **and approve** PRs.
- `release`: checks successful push CI at the default branch tip, active `release.yml` and the latest `## [X.Y.Z]` changelog entry. Review the printed `--sha … --apply` command. It creates a lightweight tag; the repository workflow publishes the release.

## crates.io

```sh
gh mt audit --crates owner/tool
gh mt crates trust owner/tool tool-cli
```

[After first publication](../../docs/releases.md), restrict `crates-io` to `v*` tags. For a different caller use `--workflow release-lib.yml`.

To apply, pipe a short-lived, crate-scoped **Trusted Publishing management** token from your credential manager to `gh mt crates trust owner/tool tool-cli --apply`. Never use the bootstrap token. Revoke both credentials separately after verification.
