use std::process::Command;

#[test]
fn version_reports_package_version() {
    let output = Command::new(env!("CARGO_BIN_EXE_fixture-cli"))
        .arg("--version")
        .output()
        .unwrap();

    assert!(output.status.success());
    assert_eq!(String::from_utf8_lossy(&output.stdout), "fixture-cli 0.1.0\n");
}

#[test]
fn check_finds_sample_from_cwd() {
    let output = Command::new(env!("CARGO_BIN_EXE_fixture-cli"))
        .arg("--check")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap();

    assert!(output.status.success());
    assert_eq!(String::from_utf8_lossy(&output.stdout), "ok: examples/sample.txt\n");
}

#[test]
fn check_fails_without_sample() {
    let dir = std::env::temp_dir().join(format!("fixture-cli-missing-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_fixture-cli"))
        .arg("--check")
        .current_dir(&dir)
        .output()
        .unwrap();

    std::fs::remove_dir_all(&dir).unwrap();
    assert!(!output.status.success());
}
