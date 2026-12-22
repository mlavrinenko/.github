use fixture_lib::{VERSION, greeting};

#[test]
fn exposes_public_api() {
    assert_eq!(VERSION, "0.1.0");
    assert_eq!(greeting(), "Hello from fixture-lib!");
}
