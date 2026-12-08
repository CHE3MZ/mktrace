//! Command line behaviour, driven through the compiled binary.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Absolute path to a file in the shared test asset directory.
fn asset(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("assets")
        .join("tests")
        .join(name)
}

/// A clean directory under the system temp directory for one test.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join("mktrace-cli-tests").join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create scratch directory");
    dir
}

/// Run the binary in `cwd` and collect its output.
fn run(args: &[&str], cwd: &Path) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_mktrace"))
        .args(args)
        .current_dir(cwd)
        .output()
        .expect("spawn mktrace")
}

#[test]
fn writes_an_explicit_output() {
    let dir = scratch("explicit");
    let output = dir.join("out.svg");
    let input = asset("base_image_2.png");
    let result = run(
        &[
            input.to_str().unwrap(),
            "--preset",
            "bw",
            "--output",
            output.to_str().unwrap(),
        ],
        &dir,
    );
    assert!(
        result.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    let text = fs::read_to_string(&output).expect("read the written svg");
    assert!(text.starts_with("<?xml"));
    assert!(text.contains("<svg"));
}

#[test]
fn derives_the_output_name_in_the_working_directory() {
    let dir = scratch("default-name");
    let input = asset("base_image_2.png");
    let result = run(&[input.to_str().unwrap(), "--preset", "bw"], &dir);
    assert!(
        result.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(dir.join("base_image_2.svg").exists());
}

#[test]
fn a_missing_input_fails_with_a_message() {
    let dir = scratch("missing-input");
    let result = run(&[], &dir);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("no input image"));
}
