pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn greeting() -> &'static str {
    "Hello from fixture-lib!"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn returns_greeting() {
        assert_eq!(greeting(), "Hello from fixture-lib!");
    }
}
