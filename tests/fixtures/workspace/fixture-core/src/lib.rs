pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn answer() -> u32 {
    42
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn returns_answer() {
        assert_eq!(answer(), 42);
    }
}
