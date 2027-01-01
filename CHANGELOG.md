# Changelog

## [2.3.0]

- Set `profile: binary` on Rust checks and releases to ship one native executable without packaging or publishing crates. Mixed-version workspaces and private path dependencies are supported. The binary package sets the tag version.
- Use `test-targets` to select portable Cargo tests for the native matrix without narrowing MSRV or Nix checks.

## [2.2.0]

- `gh mt protect` now allows direct pushes by default. Use `--require-pr` for the previous PR and CI requirements. Existing rulesets are never removed.
- Share `--tags` and `--environment` between `protect` and `audit`, with `--preset rust` for `v*` and `crates-io`.

## [2.1.0]

- Rename `gh-rust-maintainer` to `gh-maintainer` and support `gh mt` as a GitHub CLI extension.
- Audit multiple repositories with `audit --json`; opt into deployment checks with `--crates`.
- Preview and apply repository protections and CI-gated release tags. Move Trusted Publishing to `crates trust`.

## [2.0.0]

- Add shared Rust checks, MSRV verification, native archives and tag-gated release workflows for CLI, library and aligned workspace projects.
- Verify crates and release assets on retries. Support first-publish tokens and Trusted Publishing without an automatic token fallback.
- Restrict cache publishing to public non-forks and default the cache name to the caller's owner. Keep v1 consumers on their existing revision until explicitly upgraded.

- Include the source-installable Rust maintainer CLI for deployment audits and explicit Trusted Publishing registration.
