# gh-rust-maintainer

A small GitHub.com and crates.io helper for anyone using the shared release convention. It uses `gh` for GitHub authentication and `curl` for crates.io. No personal repository inventory or account names are built in.

From the root of a reviewed checkout:

```sh
cargo install --locked --path tools/gh-rust-maintainer
gh-rust-maintainer audit owner/tool owner/library
```

Or install it as a local GitHub CLI extension on Unix. From the repository root, build with `cargo build --locked --release`, then from `tools/gh-rust-maintainer`:

```sh
ln -s ../../target/release/gh-rust-maintainer gh-rust-maintainer
gh extension install .
gh rust-maintainer audit owner/tool owner/library
```

Keep the checkout, and rebuild after updates. Installation via `gh extension install owner/repo` would require a dedicated `gh-` repository; this monorepo supports local installation instead.

## After a crate's first publication

```sh
gh rust-maintainer trust owner/tool tool-cli
```

The default is **plan only**. It reads public crate metadata, the caller's active workflow names, and deployment settings. It checks for a matching canonical GitHub repository and a `crates-io` environment limited to the single tag pattern `v*`. Use `--workflow release-lib.yml` for a different caller filename. The audit reports observed settings, not proof of overall security or of valid token scopes. It checks up to 100 workflows and environments; absent or ambiguous policies require review.

Only after reviewing the caller code and protecting release tags, pipe a short-lived, crate-scoped token with **Trusted Publishing management** permission from your credential manager to `gh rust-maintainer trust owner/tool tool-cli --apply`. The token goes through stdin, not an argument. Never use your bootstrap publishing token for this or put the management token in Actions. The command checks for an exact match, refuses conflicting mappings, and verifies a newly created entry. It does not publish, remove secrets, change GitHub settings, or revoke credentials. Revoke the bootstrap token separately once the binding is verified.
