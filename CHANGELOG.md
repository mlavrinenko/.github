# Changelog

## [2.0.0]

- Add shared Rust checks, MSRV verification, native archives and tag-gated release workflows for CLI, library and aligned workspace projects.
- Verify crates and release assets on retries. Support first-publish tokens and Trusted Publishing without an automatic token fallback.
- Restrict cache publishing to public non-forks and default the cache name to the caller's owner. Keep v1 consumers on their existing revision until explicitly upgraded.

- Include the source-installable Rust maintainer CLI for deployment audits and explicit Trusted Publishing registration.
