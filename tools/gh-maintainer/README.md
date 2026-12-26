# gh-maintainer

GitHub.com via `gh auth login`. No checkout of the target repo. **Only `--apply` writes.**

```sh
nix run github:mlavrinenko/.github/v2.2.0 -- audit owner/tool owner/library
```

## `gh mt` with Home Manager

Set `inputs.infra.url = "github:mlavrinenko/.github/v2.2.0";` and import `infra.homeManagerModules.default` alongside `gh`. Pin the revision in `flake.lock`. This installs both `gh mt` and `gh-maintainer`.

```sh
gh mt audit owner/tool owner/library --json
gh mt protect owner/tool --preset rust
gh mt protect owner/tool --preset rust --apply
gh mt audit owner/tool --preset rust
gh mt release owner/tool 0.1.0
```

- `protect` blocks default-branch deletion and force pushes, not ordinary pushes. Only admins can create matching tags (default `v*`); nobody can move or delete them. Existing PR requirements stay in effect.
- `--preset rust` is shorthand for `--tags 'v*' --environment crates-io`. Both `protect` and `audit` accept custom policies, e.g. `--tags 'release/*' --environment pypi`. Protection creates missing environments and restricts deployment to exactly that tag pattern. Conflicting rules require manual review.
- `--require-pr` adds PRs, resolved threads and up-to-date `ci.yml` checks. Wait for a complete push run and check that the jobs also run on PRs. Repeat `--check JOB` for a subset. `--actions-prs` separately lets Actions create **and approve** PRs.
- `release`: checks successful push CI at the default branch tip, active `release.yml` and the latest `## [X.Y.Z]` changelog entry. Review the printed `--sha … --apply` command. It creates a lightweight tag; the repository workflow publishes the release.

## crates.io

```sh
gh mt audit --crates owner/tool
gh mt crates trust owner/tool tool-cli
```

Restrict deployments [before publication](../../docs/releases.md). Register Trusted Publishing afterwards. For a different caller use `--workflow release-lib.yml`.

To apply, pipe a short-lived, crate-scoped **Trusted Publishing management** token from your credential manager to `gh mt crates trust owner/tool tool-cli --apply`. Never use the bootstrap token. Revoke both credentials separately after verification.
