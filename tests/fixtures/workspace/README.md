# Fixture workspace

Virtual Cargo workspace with two dependency-free members:

- `fixture-core`: library
- `fixture-app`: binary using `fixture-core` via a versioned path dependency

Shared package metadata, including `rust-version = "1.85"`, is defined in `[workspace.package]`.

Run the workspace tests with `cargo test --workspace --offline`.
