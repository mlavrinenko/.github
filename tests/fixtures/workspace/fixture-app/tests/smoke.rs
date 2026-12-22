use std::process::Command;

#[test]
fn runs_with_versioned_path_dependency() {
    let output = Command::new(env!("CARGO_BIN_EXE_fixture-app"))
        .output()
        .unwrap();

    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "fixture-app 0.1.0 uses fixture-core 0.1.0\n"
    );
}
