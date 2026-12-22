use fixture_core::{VERSION, answer};

#[test]
fn exposes_public_api() {
    assert_eq!(VERSION, "0.1.0");
    assert_eq!(answer(), 42);
}
