# Shared Rust and Nix workflows

Use small callers in each project. Keep `just check`, application-specific smoke arguments and the decision to release in the project. Build matrices, packaging, retries and credentials handling live here.

## Adopt

Use GitHub.com and a public repository for releases. Replace the illustrative `v2.3.0` references below with the **full reviewed commit SHA**, retaining a version comment for Dependabot. Resolve a lightweight tag with `gh api repos/mlavrinenko/.github/commits/v2.3.0 --jq .sha`. The reusable workflows check out their helper actions at `job.workflow_sha`, not the caller's revision or this repository's moving default branch.

`.github/workflows/ci.yml` (keep this filename; the release gate queries it):

```yaml
name: CI
on:
  push:
    branches: [main]
  pull_request:
  schedule:
    - cron: '17 6 * * *'
permissions:
  contents: read
jobs:
  check:
    uses: mlavrinenko/.github/.github/workflows/rust-check.yml@v2.3.0
```

`.github/workflows/release.yml` (keep this filename stable for Trusted Publishing):

```yaml
name: Release
on:
  push:
    tags: ['v*']
  workflow_dispatch:
permissions:
  contents: read
jobs:
  release:
    uses: mlavrinenko/.github/.github/workflows/rust-release.yml@v2.3.0
    permissions:
      actions: read
      contents: write
      id-token: write
      attestations: write
    with:
      assets: |
        README.md
        LICENSE
        examples
      smoke: --check examples/default.toml
```

The `assets` and `smoke` examples are optional. See the [release runbook](docs/releases.md) **before the first tag**. Never pass `secrets: inherit`.

### Profiles and inputs

Use the same profile, package selection, targets and toolchain in both workflows. The shared code reads Cargo metadata (including workspace inheritance) and requires committed lockfiles and declared MSRVs.

| Profile | Selection | Output |
| --- | --- | --- |
| `cli` (default) | One package and one binary | Crate, native archives, checksums and provenance |
| `library` | One package, no binary | Crate only; no draft or GitHub release |
| `workspace` | Explicit space-separated `packages` with one version, at most one binary | Ordered crates, plus archives if a binary exists |
| `binary` | Exactly one binary across all workspace members or an explicit `packages` subset | Native archives, checksums and provenance only; no crates.io |

For a CLI distributed only through GitHub Releases, set `profile: binary` under `with:` in **both** callers. The tag must match the binary package's version, not its dependencies' versions. Unpublished members (`publish = false`), path-only dependencies and mixed versions are fine. No `cargo package`, registry credentials or `crates-io` environment are needed. Keep the release permissions above for the CI gate and attestations.

- Native defaults: Linux GNU and macOS on x86_64 and aarch64, Windows MSVC x86_64. Libraries default to Linux x86_64. Limit `targets` to a space-separated subset of [host triples](scripts/project.py). Custom musl, multiple binaries and feature flavours need separate build orchestration.
- `toolchain` defaults to `1.99.1`; set an exact version for reproducible packaging. CI also checks all selected targets on the greatest declared MSRV of the selected packages. `nix: true` runs the caller's `just audit` and `just check` via `nix develop`; scheduled runs only audit. For projects without that contract, set `nix: false` on checks and omit the schedule.
- Checks run `cargo test --locked` for the selection on every native host. When some tests need the Nix shell, pass e.g. `test-targets: --lib --bins --test=smoke` only to `rust-check.yml`. Use space-separated Cargo target selectors with `=` for names, not shell commands. This does not narrow MSRV checks or `just check`.
- Release `assets` is one path per line (default `README.md` and `LICENSE`). Supply all required license files. Archives are extracted before upload. The binary must accept `--version`; optional `smoke` is a second invocation with POSIX-quoted arguments from the extracted directory, not shell code.
- Libraries can reuse the same caller with `profile: library`; retain the release caller's permission ceiling because the reusable workflow declares optional archive jobs. Individual jobs receive narrower permissions.

## Nix cache

The independent [cache workflow](.github/workflows/nix-cache.yml) runs only on public non-forks on `main` (push or manual dispatch). Store a revocable **cache write token**, not an account token, as the caller's `CACHIX_AUTH_TOKEN`. Every writer is trusted by every cache consumer. Only grant it to repositories you trust. Protect `main`. Without a token the build runs but uploads are skipped.

```yaml
name: Nix cache
on:
  push:
    branches: [main]
  workflow_dispatch:
permissions:
  contents: read
jobs:
  publish:
    uses: mlavrinenko/.github/.github/workflows/nix-cache.yml@v2.3.0
    with:
      packages: default full  # omit for just default
      cache: my-cache         # omit to use the GitHub owner name
    secrets:
      CACHIX_AUTH_TOKEN: ${{ secrets.CACHIX_AUTH_TOKEN }}
```

The hosted Linux runner checks out the **caller**, reads the public cache, and pushes only named runtime closures. No dev shell or build intermediates. Consumers with the substituter and trusted key already configured need no additional setup. Verify the exact revision with `nix eval --raw .#packages.x86_64-linux.default.outPath`, then `nix path-info --store https://mlavrinenko.cachix.org /nix/store/...` using that output path and your cache URL.

## Development

Python 3.12+, Rust and `actionlint` are enough. There are no Python dependencies. Run `python3 -B -m unittest discover -s tests -v`. The [CI workflow](.github/workflows/ci.yml) also lints workflows and tests real CLI, library, workspace and binary-only fixtures, without registry writes. The actionlint 1.7.12 exception is limited to the two new GitHub job context properties. Protect version tags and publish new versions instead of rewriting existing tags.

## Maintainer tooling

[gh-maintainer](tools/gh-maintainer/README.md) · GitHub audits, branch and tag protection, CI-gated release tags, crates.io trust.

```sh
nix run github:mlavrinenko/.github/v2.3.0 -- audit owner/tool owner/library
```
