fn main() {
    println!(
        "fixture-app {} uses fixture-core {}",
        env!("CARGO_PKG_VERSION"),
        fixture_core::VERSION
    );
}
