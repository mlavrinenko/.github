use std::env;
use std::path::Path;
use std::process::ExitCode;

const SAMPLE: &str = "examples/sample.txt";

fn main() -> ExitCode {
    let mut check = false;

    for arg in env::args().skip(1) {
        match arg.as_str() {
            "--version" | "-V" => {
                println!("{} {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            "--check" => check = true,
            "--help" | "-h" => {
                println!("Usage: fixture-cli [--version] [--check]");
                return ExitCode::SUCCESS;
            }
            other => {
                eprintln!("unknown argument: {other}");
                return ExitCode::from(2);
            }
        }
    }

    if check {
        if Path::new(SAMPLE).is_file() {
            println!("ok: {SAMPLE}");
            return ExitCode::SUCCESS;
        }
        eprintln!("missing: {SAMPLE}");
        return ExitCode::FAILURE;
    }

    println!("Usage: fixture-cli [--version] [--check]");
    ExitCode::SUCCESS
}
