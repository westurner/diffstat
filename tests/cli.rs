use std::io::Write as _;
use std::process::{Command, Output, Stdio};

use rstest::rstest;

const PATCH: &str = "--- old.txt\n+++ new.txt\n@@ -0,0 +1 @@\n+line\n";

fn run_cli(arguments: &[&str], stdin_text: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_diffstat"))
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start diffstat");
    child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(stdin_text.as_bytes())
        .expect("write stdin");
    child.wait_with_output().expect("wait for diffstat")
}

#[rstest]
#[case::table(&["--file", "-"], "stdin_table")]
#[case::stat(&["--file", "-", "--stat"], "stdin_stat")]
fn reads_and_formats_stdin(#[case] arguments: &[&str], #[case] snapshot: &str) {
    let output = run_cli(arguments, PATCH);
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    insta::assert_snapshot!(snapshot, String::from_utf8(output.stdout).unwrap());
}

#[rstest]
#[case::table(&["--file", "-"], &["--file", "-", "--stderr"])]
#[case::stat(&["--file", "-", "--stat"], &["--file", "-", "--stat", "--stderr"])]
fn sends_counts_to_stderr_when_requested(
    #[case] stdout_arguments: &[&str],
    #[case] stderr_arguments: &[&str],
) {
    let stdout_output = run_cli(stdout_arguments, PATCH);
    let stderr_output = run_cli(stderr_arguments, PATCH);

    assert!(stdout_output.status.success());
    assert!(stderr_output.status.success());
    assert!(stderr_output.stdout.is_empty());
    assert_eq!(stderr_output.stderr, stdout_output.stdout);
}

#[test]
fn reads_patch_file() {
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    let output = run_cli(&["--file", manifest.to_str().unwrap()], "");
    assert!(output.status.success());
    insta::assert_snapshot!("file_input", String::from_utf8(output.stdout).unwrap());
}

#[test]
fn reports_file_read_error_with_exit_code_two() {
    let missing_path =
        std::env::temp_dir().join(format!("diffstat-missing-{}.diff", std::process::id()));
    let output = run_cli(&["--file", missing_path.to_str().unwrap()], "");
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).starts_with("diffstat: "));
}
