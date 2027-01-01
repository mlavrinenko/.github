# Release runbook

## Before enabling publication

For `profile: binary`, protect the default branch and release tags (for example `gh mt protect OWNER/REPO --tags 'v*'`, then `--apply` after review). Skip the registry setup below. The release goes directly from an attested draft to finalization; it never enters `crates-io`.

1. Review the pinned shared revision and the caller's release code. Require trusted changes to the default branch and `.github/workflows`. Enable immutable releases where available. Do not move an existing tag.
2. Preview `gh mt protect OWNER/REPO --preset rust` and repeat with `--apply` to create the rulesets and restrict `crates-io` to `v*` tags. For manual setup, limit tag creation to admins, block tag updates and deletion, and select only `v*` tags under Settings → Environments. Add approvals if appropriate. Environment protections and attestations depend on plan and visibility. This workflow deliberately skips private repositories and forks.
3. For an **unpublished crate only**, set a short-lived publish-new token interactively with `gh secret set CARGO_REGISTRY_TOKEN --env crates-io`. Never store a personal or Trusted Publishing management credential in Actions. The deployment job selects the environment itself, not the caller's `uses` job.
4. For an **existing crate**, configure [Trusted Publishing](https://crates.io/docs/trusted-publishing) first. Use the caller's owner, repository, **caller filename** `release.yml` and environment `crates-io`, one entry per crate. Existing crates require OIDC; a failed exchange never falls back to a stored token. The project needs a linked GitHub account and appropriate crate ownership to configure this.

## Cut a release

- Commit the version, lockfile and `## [1.2.3] - YYYY-MM-DD` changelog entry to the default branch. Missing notes fall back to GitHub-generated notes. Wait for successful **push** CI at the exact commit, not merely a PR run.
- Tag that commit `v1.2.3`, then push just that tag. A pre-release suffix marks the GitHub release as a prerelease. Build metadata is not accepted. The workflow never bumps versions or pushes commits.
- The read-only job verifies the tag, CI and, for registry profiles, packaged crates. For a CLI, all selected native builds and archive smoke tests must succeed. A separate job stages and attests a draft. For registry profiles, only then can the `crates-io` deployment publish packages in dependency order. Cargo verification already ran without publishing credentials, so the authenticated upload uses `--no-verify`. The registry checksum must match the verified crate. The final job checks the tag and draft checksum manifest before publishing it.
- After the first publication, register Trusted Publishing for the new crate, verify the entry, delete the bootstrap secret with `gh secret delete CARGO_REGISTRY_TOKEN --env crates-io`, and revoke the bootstrap token on crates.io. No caller edit is needed. A workspace adding a new crate can repeat this process for that crate only.

## Recover

Prefer **Re-run failed jobs**. To start over, `gh workflow run release.yml --ref v1.2.3` uses the existing tag as the actual workflow ref so environment rules still apply. Dispatching on `main` does not publish. If the original tag predates this workflow, follow the original release process instead.

- A managed draft is identified by tag and a commit marker. Do not remove the marker. Changed draft assets can be replaced because native rebuilds may differ. Finalized releases are verified, never overwritten. Foreign drafts, changed tags, duplicate releases, mismatched checksums and unexpected assets stop the run.
- A version already on crates.io is skipped only when its checksum matches and it is not yanked. A failed registry request is never treated as proof that a package does not exist. Re-run after transient errors; investigate actual checksum differences, including compiler/lockfile drift, before cutting another version.
- Workspace publishing is not transactional. Select all new path dependencies in `packages`, e.g. `fixture-core fixture-app`. Already published dependencies outside the selection must resolve from crates.io. If one package uploads and another fails, retry the same tagged revision. No automatic yanks or rollbacks.
- Verify an archive against `SHA256SUMS` and `gh attestation verify FILE --repo OWNER/REPO`. Attestations are for the archive bytes and checksum file, not a guarantee of application correctness.
