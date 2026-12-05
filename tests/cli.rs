use std::io::Write as _;
use std::process::{Command, Output, Stdio};

use rstest::rstest;

const PATCH: &str = "--- old.txt\n+++ new.txt\n@@ -0,0 +1 @@\n+line\n";
const COLOR_PATCH: &str = "--- old.txt\n+++ new.txt\n@@ -1 +1 @@\n-old\n+new\n";
const BINARY_PATCH: &str =
    "diff --git a/image.png b/image.png\nBinary files a/image.png and b/image.png differ\n";
const RANGE_PATCH: &str = concat!(
    "diff --git a/src/lib.rs b/src/lib.rs\n",
    "--- a/src/lib.rs\n+++ b/src/lib.rs\n",
    "@@ -1,2 +1,2 @@\n-old\n+new\n context\n",
    "@@ -3 +3 @@\n-old2\n+new2\n",
    "@@ -8,2 +8,0 @@\n-removed1\n-removed2\n",
    "@@ -0,0 +12,2 @@\n+added1\n+added2\n",
);
const RENAME_PATCH: &str = concat!(
    "diff --git a/old/name.txt b/new/name.txt\n",
    "--- a/old/name.txt\n+++ b/new/name.txt\n",
    "@@ -3 +8 @@\n-old line\n+new line\n",
);
const FORMAT_PATCH: &str = concat!(
    "From abcdef1234567890 Mon Sep 17 00:00:00 2001\n",
    "From: Ada Example <ada@example.test>\n",
    "Date: Fri, 13 Nov 2026 18:00:00 -0500\n",
    "Subject: [PATCH] Update example\n",
    "\n",
    "Update the example file.\n",
    "---\n",
    " file.txt | 2 +-\n",
    " 1 file changed, 1 insertion(+), 1 deletion(-)\n",
    "diff --git a/file.txt b/file.txt\n",
    "index 83db48f..bf269f4 100644\n",
    "--- a/file.txt\n",
    "+++ b/file.txt\n",
    "@@ -1 +1 @@\n-old\n+new\n",
);
const MULTI_FILE_PATCH: &str = concat!(
    "diff --git a/docs/guide.md b/docs/guide.md\n",
    "--- a/docs/guide.md\n+++ b/docs/guide.md\n@@ -0,0 +1 @@\n+guide\n",
    "diff --git a/src/lib.rs b/src/lib.rs\n",
    "--- a/src/lib.rs\n+++ b/src/lib.rs\n@@ -0,0 +1 @@\n+source\n",
    "diff --git a/README.md b/README.md\n",
    "--- a/README.md\n+++ b/README.md\n@@ -0,0 +1 @@\n+readme\n",
);

fn run_cli(arguments: &[&str], stdin_text: &str) -> Output {
    run_cli_with_env(arguments, stdin_text, &[])
}

fn run_cli_with_env(arguments: &[&str], stdin_text: &str, environment: &[(&str, &str)]) -> Output {
    run_cli_bytes_with_env(arguments, stdin_text.as_bytes(), environment)
}

fn run_cli_bytes_with_env(
    arguments: &[&str],
    stdin_bytes: &[u8],
    environment: &[(&str, &str)],
) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_diffstat"));
    command
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args(arguments)
        .env_remove("FORCE_COLOR")
        .env_remove("NO_COLOR")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (name, value) in environment {
        command.env(name, value);
    }
    let mut child = command.spawn().expect("start diffstat");
    child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(stdin_bytes)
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
#[case::table(
    &["--file", "-"],
    "new.txt\n",
    "Insertions  Deletions\n         1          0\n1 files changed, 1 insertions(+), 0 deletions(-)\n"
)]
#[case::stat(
    &["--file", "-", "--stat"],
    "new.txt\n",
    "1 +\n1 file changed, 1 insertion(+), 0 deletions(-)\n"
)]
fn splits_paths_and_counts(
    #[case] base_arguments: &[&str],
    #[case] expected_paths: &str,
    #[case] expected_counts: &str,
) {
    for flag in ["--stderr", "--print-counts-to-stderr"] {
        let arguments = base_arguments
            .iter()
            .copied()
            .chain([flag])
            .collect::<Vec<_>>();
        let output = run_cli(&arguments, PATCH);

        assert!(output.status.success());
        assert_eq!(String::from_utf8(output.stdout).unwrap(), expected_paths);
        assert_eq!(String::from_utf8(output.stderr).unwrap(), expected_counts);
    }
}

#[test]
fn split_output_handles_empty_diff() {
    let output = run_cli(&["--file", "-", "--print-counts-to-stderr"], "");

    assert!(output.status.success());
    assert!(output.stdout.is_empty());
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        "No file changes found.\n"
    );
}

#[test]
fn split_output_keeps_binary_file_name_on_stdout() {
    let binary_patch = "diff --git a/image.png b/image.png\nGIT binary patch\nliteral 0\n";
    let output = run_cli(
        &[
            "--file",
            "-",
            "--stat",
            "--color=always",
            "--print-counts-to-stderr",
        ],
        binary_patch,
    );

    assert!(output.status.success());
    assert_eq!(String::from_utf8(output.stdout).unwrap(), "image.png\n");
    let counts = String::from_utf8(output.stderr).unwrap();
    assert!(counts.starts_with("Bin\n"));
    assert!(counts.contains("1 file changed"));
}

#[test]
fn split_output_colors_nonbinary_table_counts() {
    let output = run_cli(
        &["--file", "-", "--color=always", "--print-counts-to-stderr"],
        COLOR_PATCH,
    );

    assert!(output.status.success());
    let counts = String::from_utf8_lossy(&output.stderr);
    assert!(counts.contains("\x1b[32m1\x1b[0m"));
    assert!(counts.contains("\x1b[31m1\x1b[0m"));
}

#[test]
fn split_output_keeps_binary_table_counts_plain() {
    let output = run_cli(
        &["--file", "-", "--color=always", "--print-counts-to-stderr"],
        BINARY_PATCH,
    );

    assert!(output.status.success());
    assert_eq!(String::from_utf8_lossy(&output.stdout), "image.png\n");
    let counts = String::from_utf8_lossy(&output.stderr);
    let binary_row = counts.lines().nth(1).expect("binary table count row");
    assert!(binary_row.contains("binary"));
    assert!(!binary_row.contains("\x1b["));
}

#[test]
fn show_line_ranges_appends_grouped_ranges() {
    let output = run_cli(&["--file", "-", "--show-line-ranges"], RANGE_PATCH);
    assert!(output.status.success());
    let report = String::from_utf8_lossy(&output.stdout);
    assert!(report.ends_with(
        "src/lib.rs\tsrc/lib.rs\t-\t1\t3\nsrc/lib.rs\tsrc/lib.rs\t+\t1\t3\nsrc/lib.rs\tsrc/lib.rs\t-\t8\t9\nsrc/lib.rs\tsrc/lib.rs\t+\t12\t13\n"
    ));
}

#[test]
fn show_line_ranges_includes_old_and_new_filenames() {
    let output = run_cli(&["--file", "-", "--show-line-ranges"], RENAME_PATCH);
    assert!(output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stdout).ends_with(
            "old/name.txt\tnew/name.txt\t-\t3\t3\nold/name.txt\tnew/name.txt\t+\t8\t8\n"
        )
    );
}

#[test]
fn show_line_ranges_in_split_output() {
    let output = run_cli(
        &["--file", "-", "--stderr", "--show-line-ranges"],
        RANGE_PATCH,
    );
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("src/lib.rs\n"));
    assert!(String::from_utf8_lossy(&output.stderr).ends_with(
        "src/lib.rs\tsrc/lib.rs\t-\t1\t3\nsrc/lib.rs\tsrc/lib.rs\t+\t1\t3\nsrc/lib.rs\tsrc/lib.rs\t-\t8\t9\nsrc/lib.rs\tsrc/lib.rs\t+\t12\t13\n"
    ));
}

#[test]
fn includes_tsv_header_when_requested() {
    let output = run_cli(
        &["--file", "-", "--show-line-ranges", "--include-tsv-header"],
        RANGE_PATCH,
    );
    assert!(output.status.success());
    let report = String::from_utf8_lossy(&output.stdout);
    assert!(report.ends_with(
        "a\tb\tt\ts\te\nsrc/lib.rs\tsrc/lib.rs\t-\t1\t3\nsrc/lib.rs\tsrc/lib.rs\t+\t1\t3\nsrc/lib.rs\tsrc/lib.rs\t-\t8\t9\nsrc/lib.rs\tsrc/lib.rs\t+\t12\t13\n"
    ));
}

#[test]
fn show_actual_diffs_adds_quoted_d_field() {
    let output = run_cli(
        &[
            "--file",
            "-",
            "--show-line-ranges",
            "--show-actual-diffs",
            "--include-tsv-header",
        ],
        RANGE_PATCH,
    );
    assert!(output.status.success());
    let report = String::from_utf8(output.stdout).unwrap();
    let tsv = report.split_once("a\tb\tt\ts\te\td\n").unwrap().1;
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(b'\t')
        .has_headers(false)
        .from_reader(tsv.as_bytes());
    let records = reader.records().collect::<Result<Vec<_>, _>>().unwrap();
    assert_eq!(records.len(), 4);
    assert_eq!(records[0].get(0), Some("src/lib.rs"));
    assert_eq!(records[0].get(1), Some("src/lib.rs"));
    assert_eq!(records[0].get(5), Some("-old\n-old2"));
    assert_eq!(records[1].get(5), Some("+new\n+new2"));
    assert_eq!(records[2].get(5), Some("-removed1\n-removed2"));
    assert_eq!(records[3].get(5), Some("+added1\n+added2"));
}

#[test]
fn serializes_grouped_ranges_as_json() {
    let output = run_cli(&["--file", "-", "--format", "json"], RANGE_PATCH);
    assert!(output.status.success());
    let files: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(files[0]["path"], "src/lib.rs");
    assert_eq!(files[0]["ranges"][0]["t"], "-");
    assert_eq!(files[0]["ranges"][0]["s"], 1);
    assert_eq!(files[0]["ranges"][0]["e"], 3);
    assert_eq!(files[0]["ranges"][3]["t"], "+");
    assert_eq!(files[0]["ranges"][3]["s"], 12);
}

#[test]
fn serializes_one_file_per_jsonlines_record() {
    let output = run_cli(&["--file", "-", "--format", "jsonlines"], MULTI_FILE_PATCH);
    assert!(output.status.success());
    let records = String::from_utf8(output.stdout).unwrap();
    let values = records
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(values.len(), 3);
    assert_eq!(values[0]["path"], "docs/guide.md");
}

#[test]
fn serializes_grouped_ranges_as_yaml() {
    let output = run_cli(&["--file", "-", "--format", "yaml"], RANGE_PATCH);
    assert!(output.status.success());
    let files: serde_yaml::Value = serde_yaml::from_slice(&output.stdout).unwrap();
    assert_eq!(files[0]["path"], "src/lib.rs");
    assert_eq!(files[0]["ranges"][3]["t"], "+");
    assert_eq!(files[0]["ranges"][3]["e"], 13);
}

#[test]
fn parse_patch_flag_adds_git_index_metadata() {
    let output = run_cli(
        &["--file", "-", "--parse-patch", "--format", "json"],
        FORMAT_PATCH,
    );
    assert!(output.status.success());
    let files: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(files[0]["index"]["old_oid"], "83db48f");
    assert_eq!(files[0]["index"]["new_oid"], "bf269f4");
    assert_eq!(files[0]["index"]["mode"], "100644");
    assert!(files[0].get("old_timestamp").is_none());
}

#[test]
fn parse_patch_flag_adds_gnu_timestamps() {
    let gnu_patch = concat!(
        "--- old/file.txt\t2026-11-13 18:00:00.000000000 -0500\n",
        "+++ new/file.txt\t2026-11-13 18:01:00.000000000 -0500\n",
        "@@ -1 +1 @@\n-old\n+new\n",
    );
    let output = run_cli(
        &["--file", "-", "--parse-patch", "--format", "json"],
        gnu_patch,
    );
    assert!(output.status.success());
    let files: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        files[0]["old_timestamp"],
        "2026-11-13 18:00:00.000000000 -0500"
    );
    assert_eq!(
        files[0]["new_timestamp"],
        "2026-11-13 18:01:00.000000000 -0500"
    );
}

#[test]
fn parse_git_format_patch_includes_envelope_headers_and_message() {
    let output = run_cli(
        &[
            "--file",
            "-",
            "--parse-git-format-patch",
            "--format",
            "json",
        ],
        FORMAT_PATCH,
    );
    assert!(output.status.success());
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        report["format_patch"]["envelope"],
        "From abcdef1234567890 Mon Sep 17 00:00:00 2001"
    );
    assert_eq!(report["format_patch"]["headers"][2]["name"], "Subject");
    assert_eq!(
        report["format_patch"]["message"],
        "Update the example file."
    );
    assert_eq!(report["files"][0]["index"]["old_oid"], "83db48f");
}

#[test]
fn parse_git_format_patch_yaml_wraps_metadata_and_files() {
    let output = run_cli(
        &[
            "--file",
            "-",
            "--parse-git-format-patch",
            "--format",
            "yaml",
        ],
        FORMAT_PATCH,
    );
    assert!(output.status.success());
    let report: serde_yaml::Value = serde_yaml::from_slice(&output.stdout).unwrap();
    assert_eq!(report["format_patch"]["headers"][0]["name"], "From");
    assert_eq!(report["files"][0]["index"]["old_oid"], "83db48f");
}

#[test]
fn parse_git_format_patch_jsonlines_starts_with_metadata_record() {
    let output = run_cli(
        &[
            "--file",
            "-",
            "--parse-git-format-patch",
            "--format",
            "jsonlines",
        ],
        FORMAT_PATCH,
    );
    assert!(output.status.success());
    let records = String::from_utf8(output.stdout).unwrap();
    let values = records
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(values.len(), 2);
    assert!(values[0].get("format_patch").is_some());
    assert_eq!(values[1]["file"]["path"], "file.txt");
}

#[test]
fn parse_git_format_patch_emits_text_envelope() {
    let output = run_cli(&["--file", "-", "--parse-git-format-patch"], FORMAT_PATCH);
    assert!(output.status.success());
    let report = String::from_utf8_lossy(&output.stdout);
    assert!(
        report.starts_with("From abcdef1234567890 Mon Sep 17 00:00:00 2001\nFrom: Ada Example")
    );
    assert!(report.contains("Subject: [PATCH] Update example"));
    assert!(report.contains("Update the example file."));
    assert!(report.contains("file.txt"));
}

#[test]
fn parse_git_format_patch_emits_empty_message_cleanly() {
    let patch = concat!(
        "From deadbeef Mon Sep 17 00:00:00 2001\n",
        "From: Ada Example <ada@example.test>\n",
        "\n",
        "---\n",
        "diff --git a/file.txt b/file.txt\n",
        "index old..new 100644\n",
        "--- a/file.txt\n+++ b/file.txt\n@@ -1 +1 @@\n-old\n+new\n",
    );
    let output = run_cli(&["--file", "-", "--parse-git-format-patch"], patch);
    assert!(output.status.success());
    let report = String::from_utf8_lossy(&output.stdout);
    assert!(report.starts_with("From deadbeef Mon Sep 17 00:00:00 2001\n"));
    assert!(report.contains("file.txt"));
}

#[test]
fn parse_git_format_patch_requires_format_patch_input() {
    let output = run_cli(&["--file", "-", "--parse-git-format-patch"], PATCH);
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("requires a format-patch envelope"));
}

#[test]
fn patch_metadata_is_omitted_by_default() {
    let output = run_cli(&["--file", "-", "--format", "json"], FORMAT_PATCH);
    assert!(output.status.success());
    let files: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(files.is_array());
    assert!(files[0].get("index").is_none());
}

#[test]
fn writes_serialized_output_to_file_only() {
    let output_path =
        std::env::temp_dir().join(format!("diffstat-output-{}.json", std::process::id()));
    let output = run_cli(
        &["--file", "-", "--format", "json", "--output"],
        RANGE_PATCH,
    );
    assert!(!output.status.success());

    let output = run_cli(
        &[
            "--file",
            "-",
            "--format",
            "json",
            "--output",
            output_path.to_str().unwrap(),
        ],
        RANGE_PATCH,
    );
    assert!(output.status.success());
    assert!(output.stdout.is_empty());
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&output_path).unwrap()).unwrap();
    assert_eq!(saved[0]["path"], "src/lib.rs");
    std::fs::remove_file(output_path).unwrap();
}

#[test]
fn rejects_split_output_with_serialized_formats() {
    let output = run_cli(&["--file", "-", "--format", "json", "--stderr"], PATCH);
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("--stderr can only be used"));
}

#[test]
fn rejects_split_output_with_file_destination() {
    let output_path =
        std::env::temp_dir().join(format!("diffstat-split-output-{}.txt", std::process::id()));
    let output = run_cli(
        &[
            "--file",
            "-",
            "--stderr",
            "--output",
            output_path.to_str().unwrap(),
        ],
        PATCH,
    );
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("--stderr cannot be combined"));
}

#[rstest]
#[case::short_exclude(
    &["--file", "-", "-x", "*.md"],
    &["src/lib.rs"],
    &["docs/guide.md", "README.md"]
)]
#[case::long_exclude_from(
    &["--file", "-", "--exclude-from", "tests/fixtures/filter-patterns.txt"],
    &["src/lib.rs"],
    &["docs/guide.md", "README.md"]
)]
#[case::long_include(
    &["--file", "-", "--include=src/*.rs"],
    &["src/lib.rs"],
    &["docs/guide.md", "README.md"]
)]
#[case::short_include_from(
    &["--file", "-", "-I", "tests/fixtures/filter-patterns.txt"],
    &["docs/guide.md", "README.md"],
    &["src/lib.rs"]
)]
fn filters_files(
    #[case] arguments: &[&str],
    #[case] included_paths: &[&str],
    #[case] excluded_paths: &[&str],
) {
    let output = run_cli(arguments, MULTI_FILE_PATCH);
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    let report = String::from_utf8(output.stdout).unwrap();
    for path in included_paths {
        assert!(report.contains(path), "expected {path} in:\n{report}");
    }
    for path in excluded_paths {
        assert!(
            !report.contains(path),
            "did not expect {path} in:\n{report}"
        );
    }
}

#[test]
fn exclusions_take_precedence_over_inclusions() {
    let output = run_cli(
        &["--file", "-", "-i", "*.md", "-x", "README.md"],
        MULTI_FILE_PATCH,
    );
    assert!(output.status.success());
    let report = String::from_utf8(output.stdout).unwrap();
    assert!(report.contains("docs/guide.md"));
    assert!(!report.contains("README.md"));
    assert!(!report.contains("src/lib.rs"));
}

#[rstest]
#[case::table(
    &["--file", "-", "--color=always"],
    "\x1b[32m1\x1b[0m",
    "\x1b[31m1\x1b[0m"
)]
#[case::stat(
    &["--file", "-", "--stat", "--color=always"],
    "\x1b[32m+\x1b[0m",
    "\x1b[31m-\x1b[0m"
)]
fn explicitly_colors_additions_and_deletions(
    #[case] arguments: &[&str],
    #[case] green: &str,
    #[case] red: &str,
) {
    let output = run_cli(arguments, COLOR_PATCH);
    assert!(output.status.success());
    let report = String::from_utf8(output.stdout).unwrap();
    assert!(
        report.contains(green),
        "missing green output in:\n{report:?}"
    );
    assert!(report.contains(red), "missing red output in:\n{report:?}");
}

#[test]
fn bare_color_uses_auto_and_is_plain_when_piped() {
    let output = run_cli(&["--file", "-", "--color"], COLOR_PATCH);
    assert!(output.status.success());
    assert!(!String::from_utf8_lossy(&output.stdout).contains("\x1b["));
}

#[test]
fn force_color_enables_auto_color() {
    let output = run_cli_with_env(&["--file", "-"], COLOR_PATCH, &[("FORCE_COLOR", "1")]);
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("\x1b[32m"));
}

#[test]
fn force_color_zero_keeps_auto_output_plain() {
    let output = run_cli_with_env(&["--file", "-"], COLOR_PATCH, &[("FORCE_COLOR", "0")]);
    assert!(output.status.success());
    assert!(!String::from_utf8_lossy(&output.stdout).contains("\x1b["));
}

#[test]
fn empty_force_color_keeps_auto_output_plain() {
    let output = run_cli_with_env(&["--file", "-"], COLOR_PATCH, &[("FORCE_COLOR", "")]);
    assert!(output.status.success());
    assert!(!String::from_utf8_lossy(&output.stdout).contains("\x1b["));
}

#[test]
fn no_color_disables_auto_even_when_force_color_is_set() {
    let output = run_cli_with_env(
        &["--file", "-"],
        COLOR_PATCH,
        &[("FORCE_COLOR", "1"), ("NO_COLOR", "1")],
    );
    assert!(output.status.success());
    assert!(!String::from_utf8_lossy(&output.stdout).contains("\x1b["));
}

#[test]
fn explicit_color_choices_override_environment() {
    let always = run_cli_with_env(
        &["--file", "-", "--color=always"],
        COLOR_PATCH,
        &[("NO_COLOR", "1")],
    );
    let never = run_cli_with_env(
        &["--file", "-", "--color=never"],
        COLOR_PATCH,
        &[("FORCE_COLOR", "1")],
    );
    assert!(always.status.success());
    assert!(never.status.success());
    assert!(String::from_utf8_lossy(&always.stdout).contains("\x1b[32m"));
    assert!(!String::from_utf8_lossy(&never.stdout).contains("\x1b["));
}

#[test]
fn does_not_color_binary_table_counts() {
    let output = run_cli(&["--file", "-", "--color=always"], BINARY_PATCH);
    assert!(output.status.success());
    let report = String::from_utf8_lossy(&output.stdout);
    let binary_row = report.lines().nth(1).expect("binary table row");
    assert!(binary_row.contains("binary"));
    assert!(!binary_row.contains("\x1b["));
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

#[test]
fn handles_invalid_utf8_from_stdin_file_and_patterns() {
    let patch: &[u8] = b"diff -Naur a/image.png b/image.png\n--- a/image.png\t2026-05-22\n+++ b/image.png\t1970-01-01\n@@ -1,2 +0,0 @@\n-\x89PNG\r\n-\x00\x00\x00\rIHDR\xff\n";
    let stdin_output = run_cli_bytes_with_env(
        &["--file", "-", "--format", "json", "--show-actual-diffs"],
        patch,
        &[],
    );
    assert!(stdin_output.status.success());
    let files: serde_json::Value = serde_json::from_slice(&stdin_output.stdout).unwrap();
    assert_eq!(files[0]["path"], "b/image.png");
    assert_eq!(files[0]["deletions"], 2);
    assert_eq!(files[0]["additions"], 0);
    assert_eq!(
        files[0]["ranges"][0]["d"]["display"],
        "-%89PNG%0D\n-%00%00%00%0DIHDR%FF"
    );
    assert_eq!(
        files[0]["ranges"][0]["d"]["bytes"],
        serde_json::json!([
            45, 137, 80, 78, 71, 13, 10, 45, 0, 0, 0, 13, 73, 72, 68, 82, 255
        ])
    );

    let diff_path =
        std::env::temp_dir().join(format!("diffstat-invalid-utf8-{}.diff", std::process::id()));
    let pattern_path = std::env::temp_dir().join(format!(
        "diffstat-invalid-utf8-patterns-{}.txt",
        std::process::id()
    ));
    let multi_patch: &[u8] = b"--- a/keep.txt\n+++ b/keep.txt\n@@ -1 +1 @@\n-\xff\n+\xfe\n--- a/drop-\xe9.txt\n+++ b/drop-\xe9.txt\n@@ -1 +1 @@\n-a\n+b\n";
    std::fs::write(&diff_path, multi_patch).unwrap();
    std::fs::write(&pattern_path, b"*drop-\xe9*\n").unwrap();

    let file_output = run_cli_bytes_with_env(
        &[
            "--file",
            diff_path.to_str().unwrap(),
            "--exclude-from",
            pattern_path.to_str().unwrap(),
            "--stat",
        ],
        b"",
        &[],
    );
    std::fs::remove_file(&diff_path).unwrap();
    std::fs::remove_file(&pattern_path).unwrap();

    assert!(file_output.status.success());
    let report = String::from_utf8(file_output.stdout).unwrap();
    assert!(report.contains("b/keep.txt"));
    assert!(!report.contains("drop-"));
    assert!(report.contains("1 file changed, 1 insertion(+), 1 deletion(-)"));
}

#[test]
fn displays_and_serializes_invalid_utf8_paths_losslessly() {
    let patch = b"--- a/caf\xe9.txt\n+++ b/caf\xe9.txt\n@@ -1 +1 @@\n-old\n+new\n";
    let output = run_cli_bytes_with_env(&["--file", "-", "--stat"], patch, &[]);
    assert!(output.status.success());
    let report = String::from_utf8(output.stdout).unwrap();
    assert!(report.contains("b/caf%E9.txt | 2 +-"));

    let output = run_cli_bytes_with_env(&["--file", "-", "--format", "json"], patch, &[]);
    assert!(output.status.success());
    let files: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        files[0]["path"],
        serde_json::json!({
            "display": "b/caf%E9.txt",
            "bytes": [98, 47, 99, 97, 102, 233, 46, 116, 120, 116]
        })
    );
}

#[test]
fn serializes_invalid_format_patch_metadata_losslessly() {
    let patch = b"From commit-\xff\nSubject: change-\xfe\n\nMessage \xfd\n---\n";
    let output = run_cli_bytes_with_env(
        &[
            "--file",
            "-",
            "--parse-git-format-patch",
            "--format",
            "json",
        ],
        patch,
        &[],
    );
    assert!(output.status.success());
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        report["format_patch"]["envelope"],
        serde_json::json!({
            "display": "From commit-%FF",
            "bytes": [70, 114, 111, 109, 32, 99, 111, 109, 109, 105, 116, 45, 255]
        })
    );
    assert_eq!(
        report["format_patch"]["headers"][0]["value"]["bytes"],
        serde_json::json!([99, 104, 97, 110, 103, 101, 45, 254])
    );
    assert_eq!(
        report["format_patch"]["message"]["bytes"],
        serde_json::json!([77, 101, 115, 115, 97, 103, 101, 32, 253])
    );
}
