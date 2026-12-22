# fixture-lib

Dependency-free fixture library used by packaging tests.

## Usage

```rust
assert_eq!(fixture_lib::VERSION, "0.1.0");
assert_eq!(fixture_lib::greeting(), "Hello from fixture-lib!");
```

Run the tests with `cargo test --offline`.
