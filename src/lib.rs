//! Parse unified diffs and render per-file change statistics.
//!
//! The parser recognizes unified diff file headers, hunk contents, and Git
//! binary-file markers. The resulting [`FileStat`] values can be rendered as
//! either a count table or Git-style diffstat output.

use std::fmt::Write as _;

/// Change counts and binary-file status for one file in a diff.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileStat {
    /// Path of the changed file, with Git's `a/` or `b/` prefix removed.
    pub path: String,
    /// Number of added lines in the file's diff hunks.
    pub additions: usize,
    /// Number of deleted lines in the file's diff hunks.
    pub deletions: usize,
    /// Whether the diff marks this file as binary.
    pub binary: bool,
}

impl FileStat {
    fn new(path: String) -> Self {
        Self {
            path,
            ..Self::default()
        }
    }

    fn changed_lines(&self) -> usize {
        self.additions + self.deletions
    }
}

/// Output layout used to render parsed file statistics.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Format {
    /// A table with separate insertion and deletion counts.
    #[default]
    Table,
    /// Git-style diffstat rows with proportional `+` and `-` bars.
    Stat,
}

/// Parse unified diff text into per-file statistics.
///
/// Added and deleted lines are counted only within diff hunks. Git binary-file
/// markers set [`FileStat::binary`] instead of contributing line counts.
pub fn parse(input: &str) -> Vec<FileStat> {
    let mut files: Vec<FileStat> = Vec::new();
    let mut current: Option<usize> = None;
    let mut old_path: Option<String> = None;
    let mut git_header_pending = false;
    let mut in_hunk = false;
    let mut old_remaining = 0usize;
    let mut new_remaining = 0usize;

    for line in input.lines() {
        if in_hunk {
            let file_index = current.expect("an active hunk always has a current file");
            let Some(marker) = line.chars().next() else {
                in_hunk = false;
                continue;
            };
            match marker {
                '+' => {
                    files[file_index].additions += 1;
                    new_remaining = new_remaining.saturating_sub(1);
                }
                '-' => {
                    files[file_index].deletions += 1;
                    old_remaining = old_remaining.saturating_sub(1);
                }
                ' ' => {
                    old_remaining = old_remaining.saturating_sub(1);
                    new_remaining = new_remaining.saturating_sub(1);
                }
                '\\' => continue,
                _ => in_hunk = false,
            }
            if matches!(marker, '+' | '-' | ' ') {
                if old_remaining == 0 && new_remaining == 0 {
                    in_hunk = false;
                }
                continue;
            }
        }

        if let Some(paths) = line.strip_prefix("diff --git ") {
            let tokens = split_quoted_tokens(paths);
            current = tokens.get(1).map(|path| {
                let path = strip_git_prefix(path);
                files.push(FileStat::new(path));
                files.len() - 1
            });
            git_header_pending = current.is_some();
            old_path = None;
            in_hunk = false;
            continue;
        }

        if let Some(path) = line.strip_prefix("--- ") {
            old_path = Some(header_path(path));
            in_hunk = false;
            continue;
        }

        if let Some(path) = line.strip_prefix("+++ ") {
            if let Some(old_path_value) = old_path.take() {
                let new_path = header_path(path);
                let filename = if new_path == "/dev/null" {
                    old_path_value
                } else {
                    new_path
                };
                if git_header_pending {
                    let index = current.expect("a pending Git header has a current file");
                    files[index].path = strip_git_prefix(&filename);
                } else {
                    files.push(FileStat::new(filename));
                    current = Some(files.len() - 1);
                }
                git_header_pending = false;
            }
            continue;
        }

        if let Some((_, new_path)) = binary_paths(line) {
            let filename = strip_git_prefix(new_path);
            if git_header_pending {
                let index = current.expect("a pending Git header has a current file");
                files[index].binary = true;
            } else if let Some(index) = current.filter(|index| {
                files[*index].path == filename && files[*index].changed_lines() == 0
            }) {
                files[index].binary = true;
            } else {
                files.push(FileStat {
                    path: filename,
                    binary: true,
                    ..FileStat::default()
                });
                current = Some(files.len() - 1);
            }
            git_header_pending = false;
            in_hunk = false;
            continue;
        }

        if line == "GIT binary patch" {
            if let Some(index) = current {
                files[index].binary = true;
            }
            git_header_pending = false;
            in_hunk = false;
            continue;
        }

        if let Some((old_count, new_count)) = hunk_counts(line) {
            if current.is_none() {
                if let Some(path) = old_path.take() {
                    files.push(FileStat::new(path));
                    current = Some(files.len() - 1);
                }
            }
            if current.is_some() {
                old_remaining = old_count;
                new_remaining = new_count;
                in_hunk = old_remaining > 0 || new_remaining > 0;
            }
        }
    }

    files
}

/// Render file statistics using the selected output layout.
pub fn format(files: &[FileStat], output_format: Format) -> String {
    format_with_color(files, output_format, false)
}

/// Render file statistics, optionally coloring additions and deletions.
///
/// Additions are green and deletions are red when `color` is enabled.
pub fn format_with_color(files: &[FileStat], output_format: Format, color: bool) -> String {
    match output_format {
        Format::Table => format_table_with_color(files, color),
        Format::Stat => format_stat_with_color(files, color),
    }
}

/// Render file paths separately from their change counts.
///
/// The returned path string is intended for standard output and the returned
/// count string for standard error. Count formatting, summaries, and optional
/// color match [`format_with_color`].
pub fn format_split_with_color(
    files: &[FileStat],
    output_format: Format,
    color: bool,
) -> (String, String) {
    if files.is_empty() {
        return (String::new(), "No file changes found.\n".to_owned());
    }

    let mut paths = String::new();
    let mut counts = String::new();
    match output_format {
        Format::Table => {
            writeln!(&mut counts, "{:>10}  {:>9}", "Insertions", "Deletions").unwrap();
            for file in files {
                writeln!(&mut paths, "{}", file.path).unwrap();
                let additions = if file.binary {
                    "binary".to_owned()
                } else {
                    file.additions.to_string()
                };
                let deletions = if file.binary {
                    "binary".to_owned()
                } else {
                    file.deletions.to_string()
                };
                write_aligned(
                    &mut counts,
                    &additions,
                    10,
                    (color && !file.binary).then_some("32"),
                );
                counts.push_str("  ");
                write_aligned(
                    &mut counts,
                    &deletions,
                    9,
                    (color && !file.binary).then_some("31"),
                );
                counts.push('\n');
            }
        }
        Format::Stat => {
            let count_width = files
                .iter()
                .map(|file| {
                    if file.binary {
                        3
                    } else {
                        file.changed_lines().to_string().len()
                    }
                })
                .max()
                .unwrap_or(1);
            for file in files {
                writeln!(&mut paths, "{}", file.path).unwrap();
                let count = if file.binary {
                    "Bin".to_owned()
                } else {
                    file.changed_lines().to_string()
                };
                write!(&mut counts, "{:>count_width$}", count).unwrap();
                write_stat_bar(&mut counts, file, color);
                counts.push('\n');
            }
        }
    }
    write_summary(&mut counts, files, output_format == Format::Stat, color);
    (paths, counts)
}

/// Render a table of per-file insertion and deletion counts.
///
/// Binary files are labeled as binary, and a summary row is appended. If
/// `files` is empty, the output reports that no changes were found.
pub fn format_table(files: &[FileStat]) -> String {
    format_table_with_color(files, false)
}

fn format_table_with_color(files: &[FileStat], color: bool) -> String {
    if files.is_empty() {
        return "No file changes found.\n".to_owned();
    }

    let path_width = files
        .iter()
        .map(|file| file.path.len())
        .max()
        .unwrap_or(4)
        .max(4);
    let mut output = String::new();
    writeln!(
        output,
        "{:<path_width$}  {:>10}  {:>9}",
        "File", "Insertions", "Deletions"
    )
    .unwrap();

    for file in files {
        let additions = if file.binary {
            "binary".to_owned()
        } else {
            file.additions.to_string()
        };
        let deletions = if file.binary {
            "binary".to_owned()
        } else {
            file.deletions.to_string()
        };
        write!(output, "{:<path_width$}  ", file.path).unwrap();
        write_aligned(
            &mut output,
            &additions,
            10,
            (color && !file.binary).then_some("32"),
        );
        output.push_str("  ");
        write_aligned(
            &mut output,
            &deletions,
            9,
            (color && !file.binary).then_some("31"),
        );
        output.push('\n');
    }

    write_summary(&mut output, files, false, color);
    output
}

/// Render Git-style diffstat bars and a summary of all file changes.
///
/// Each bar is limited to 50 characters. Binary files are shown with `Bin`
/// instead of a line count. If `files` is empty, the output reports that no
/// changes were found.
pub fn format_stat(files: &[FileStat]) -> String {
    format_stat_with_color(files, false)
}

fn format_stat_with_color(files: &[FileStat], color: bool) -> String {
    if files.is_empty() {
        return "No file changes found.\n".to_owned();
    }

    let path_width = files.iter().map(|file| file.path.len()).max().unwrap_or(0);
    let count_width = files
        .iter()
        .map(|file| {
            if file.binary {
                3
            } else {
                file.changed_lines().to_string().len()
            }
        })
        .max()
        .unwrap_or(1);
    let mut output = String::new();

    for file in files {
        let count = if file.binary {
            "Bin".to_owned()
        } else {
            file.changed_lines().to_string()
        };
        write!(
            output,
            "{:<path_width$} | {:>count_width$}",
            file.path, count
        )
        .unwrap();

        write_stat_bar(&mut output, file, color);
        output.push('\n');
    }

    write_summary(&mut output, files, true, color);
    output
}

fn write_stat_bar(output: &mut String, file: &FileStat, color: bool) {
    let changed = file.changed_lines();
    if changed > 0 {
        let bar_length = changed.min(50);
        let mut plus_count =
            ((bar_length as f64 * file.additions as f64 / changed as f64) + 0.5) as usize;
        if file.additions > 0 && plus_count == 0 {
            plus_count = 1;
        }
        if file.deletions > 0 && plus_count >= bar_length {
            plus_count = bar_length - 1;
        }
        output.push(' ');
        write_colored(output, &"+".repeat(plus_count), color.then_some("32"));
        write_colored(
            output,
            &"-".repeat(bar_length - plus_count),
            color.then_some("31"),
        );
    }
}

fn write_aligned(output: &mut String, text: &str, width: usize, color: Option<&str>) {
    output.extend(std::iter::repeat_n(' ', width.saturating_sub(text.len())));
    write_colored(output, text, color);
}

fn write_colored(output: &mut String, text: &str, color: Option<&str>) {
    if let Some(color) = color {
        write!(output, "\x1b[{color}m{text}\x1b[0m").unwrap();
    } else {
        output.push_str(text);
    }
}

fn write_summary(output: &mut String, files: &[FileStat], git_grammar: bool, color: bool) {
    let insertions: usize = files.iter().map(|file| file.additions).sum();
    let deletions: usize = files.iter().map(|file| file.deletions).sum();
    let file_noun = if git_grammar && files.len() == 1 {
        "file"
    } else {
        "files"
    };
    let insertion_noun = if git_grammar && insertions == 1 {
        "insertion"
    } else {
        "insertions"
    };
    let deletion_noun = if git_grammar && deletions == 1 {
        "deletion"
    } else {
        "deletions"
    };
    write!(output, "{} {} changed, ", files.len(), file_noun).unwrap();
    write_colored(output, &insertions.to_string(), color.then_some("32"));
    write!(output, " {}(+), ", insertion_noun).unwrap();
    write_colored(output, &deletions.to_string(), color.then_some("31"));
    writeln!(output, " {}(-)", deletion_noun).unwrap();
}

fn hunk_counts(line: &str) -> Option<(usize, usize)> {
    let mut parts = line.split_whitespace();
    if parts.next()? != "@@" {
        return None;
    }
    let old_range = parts.next()?.strip_prefix('-')?;
    let new_range = parts.next()?.strip_prefix('+')?;
    Some((range_count(old_range)?, range_count(new_range)?))
}

fn range_count(range: &str) -> Option<usize> {
    range
        .split_once(',')
        .map_or(Some(1), |(_, count)| count.parse().ok())
}

fn header_path(path: &str) -> String {
    let path = path.split_once('\t').map_or(path, |(path, _)| path);
    let tokens = split_quoted_tokens(path);
    tokens.first().cloned().unwrap_or_else(|| path.to_owned())
}

fn binary_paths(line: &str) -> Option<(&str, &str)> {
    let body = line
        .strip_prefix("Binary files ")?
        .strip_suffix(" differ")?;
    let (old_path, new_path) = body.rsplit_once(" and ")?;
    Some((old_path, new_path))
}

fn strip_git_prefix(path: &str) -> String {
    path.strip_prefix("a/")
        .or_else(|| path.strip_prefix("b/"))
        .unwrap_or(path)
        .to_owned()
}

fn split_quoted_tokens(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut token = String::new();
    let mut in_quotes = false;
    let mut escaped = false;

    for character in input.chars() {
        if escaped {
            token.push(character);
            escaped = false;
        } else if character == '\\' && in_quotes {
            escaped = true;
        } else if character == '"' {
            in_quotes = !in_quotes;
        } else if character.is_whitespace() && !in_quotes {
            if !token.is_empty() {
                tokens.push(std::mem::take(&mut token));
            }
        } else {
            token.push(character);
        }
    }

    if escaped {
        token.push('\\');
    }
    if !token.is_empty() {
        tokens.push(token);
    }
    tokens
}

#[cfg(test)]
mod tests {
    use super::{FileStat, Format, format, format_stat, format_table, parse, split_quoted_tokens};
    use rstest::rstest;

    fn file_stat(path: &str, additions: usize, deletions: usize, binary: bool) -> FileStat {
        FileStat {
            path: path.to_owned(),
            additions,
            deletions,
            binary,
        }
    }

    #[test]
    fn parses_hunks_and_header_like_content() {
        let patch = "--- old/source.txt\n+++ new/source.txt\n@@ -1,2 +1,2 @@\n--- deleted content\n+++ added content\n context\n";
        assert_eq!(
            parse(patch),
            vec![FileStat {
                path: "new/source.txt".into(),
                additions: 1,
                deletions: 1,
                binary: false,
            }]
        );
    }

    #[test]
    fn parses_git_paths_and_binary_files() {
        let patch = "diff --git \"a/old name.txt\" \"b/new name.txt\"\n--- \"a/old name.txt\"\n+++ \"b/new name.txt\"\n@@ -0,0 +1 @@\n+line\ndiff --git a/image.png b/image.png\nGIT binary patch\nliteral 0\n";
        let files = parse(patch);
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].path, "new name.txt");
        assert_eq!(files[0].additions, 1);
        assert_eq!(files[1].path, "image.png");
        assert!(files[1].binary);
    }

    #[test]
    fn prints_git_style_stat_and_summary() {
        let files = parse("--- a/file.txt\n+++ b/file.txt\n@@ -1,2 +1,3 @@\n-old\n+new\n+added\n");
        assert_eq!(
            format_stat(&files),
            "b/file.txt | 3 ++-\n1 file changed, 2 insertions(+), 1 deletion(-)\n"
        );
        assert_eq!(format(&files, Format::Stat), format_stat(&files));
    }

    #[rstest]
    #[case::deleted_file(
        "--- a/deleted.txt\n+++ /dev/null\n@@ -1 +0,0 @@\n-removed\n",
        vec![file_stat("a/deleted.txt", 0, 1, false)]
    )]
    #[case::new_git_file(
        "diff --git a/new.txt b/new.txt\n--- /dev/null\n+++ b/new.txt\n@@ -0,0 +1 @@\n+created\n",
        vec![file_stat("new.txt", 1, 0, false)]
    )]
    #[case::git_binary_file(
        "diff --git a/image.bin b/image.bin\nBinary files a/image.bin and b/image.bin differ\n",
        vec![file_stat("image.bin", 0, 0, true)]
    )]
    #[case::standalone_binary_file(
        "--- image.bin\n+++ image.bin\nBinary files a/image.bin and b/image.bin differ\n",
        vec![file_stat("image.bin", 0, 0, true)]
    )]
    #[case::binary_path_does_not_match_current_file(
        "--- text.txt\n+++ text.txt\nBinary files a/image.bin and b/image.bin differ\n",
        vec![file_stat("text.txt", 0, 0, false), file_stat("image.bin", 0, 0, true)]
    )]
    #[case::changed_file_followed_by_binary_marker(
        "--- image.bin\n+++ image.bin\n@@ -1 +1 @@\n-old\n+new\nBinary files a/image.bin and b/image.bin differ\n",
        vec![file_stat("image.bin", 1, 1, false), file_stat("image.bin", 0, 0, true)]
    )]
    #[case::hunk_after_old_path_only(
        "--- orphan.txt\n@@ -0,0 +1 @@\n+added\n",
        vec![file_stat("orphan.txt", 1, 0, false)]
    )]
    #[case::new_header_without_old_path("+++ orphan.txt\n", vec![])]
    #[case::orphan_hunk("@@ -1 +1 @@\n+ignored\n", vec![])]
    #[case::binary_patch_without_file("GIT binary patch\n", vec![])]
    #[case::malformed_git_header(
        "diff --git only-one-token\n@@ -0,0 +1 @@\n+ignored\n",
        vec![]
    )]
    #[case::quoted_escaped_paths(
        concat!(
            "diff --git \"a/old\\ name.txt\" \"b/new\\ name.txt\"\n",
            "--- \"a/old\\ name.txt\"\n",
            "+++ \"b/new\\ name.txt\"\n",
            "@@ -0,0 +1 @@\n",
            "+line\n",
        ),
        vec![file_stat("new name.txt", 1, 0, false)]
    )]
    #[case::context_and_no_newline_marker(
        "--- file.txt\n+++ file.txt\n@@ -1,2 +1,2 @@\n-old\n+new\n\\ No newline at end of file\n context\n",
        vec![file_stat("file.txt", 1, 1, false)]
    )]
    #[case::empty_hunk_line(
        "--- file.txt\n+++ file.txt\n@@ -1 +1 @@\n\n+ignored\n",
        vec![file_stat("file.txt", 0, 0, false)]
    )]
    fn parses_diff_edge_cases(#[case] input: &str, #[case] expected: Vec<FileStat>) {
        assert_eq!(parse(input), expected);
    }

    #[rstest]
    #[case::empty("", vec![])]
    #[case::unquoted("alpha beta", vec!["alpha", "beta"])]
    #[case::quoted_space("\"alpha beta\" gamma", vec!["alpha beta", "gamma"])]
    #[case::escaped_space("\"alpha\\ beta\" gamma", vec!["alpha beta", "gamma"])]
    #[case::unquoted_backslash("alpha\\ beta", vec!["alpha\\", "beta"])]
    #[case::empty_quoted_token("\"\" gamma", vec!["gamma"])]
    #[case::trailing_escape("\"alpha\\", vec!["alpha\\"])]
    fn splits_quoted_tokens(#[case] input: &str, #[case] expected: Vec<&str>) {
        assert_eq!(split_quoted_tokens(input), expected);
    }

    #[test]
    fn snapshots_empty_formats() {
        let output = format!(
            "table:\n{}stat:\n{}",
            format(&[], Format::Table),
            format(&[], Format::Stat)
        );
        insta::assert_snapshot!("empty_formats", output);
    }

    #[test]
    fn snapshots_table_format() {
        let files = vec![
            file_stat("readme.md", 2, 1, false),
            file_stat("image.png", 0, 0, true),
        ];
        insta::assert_snapshot!("table_format", format(&files, Format::Table));
        assert_eq!(format_table(&files), format(&files, Format::Table));
    }

    #[test]
    fn snapshots_stat_bar_edges() {
        let files = vec![
            file_stat("tiny-add", 1, 999, false),
            file_stat("mostly-add", 100, 1, false),
            file_stat("all-add", 60, 0, false),
            file_stat("all-delete", 0, 60, false),
            file_stat("unchanged", 0, 0, false),
            file_stat("image.png", 0, 0, true),
        ];
        insta::assert_snapshot!("stat_bar_edges", format(&files, Format::Stat));
    }

    #[test]
    fn snapshots_singular_stat_summary() {
        let files = vec![file_stat("single.txt", 1, 1, false)];
        insta::assert_snapshot!("singular_stat_summary", format(&files, Format::Stat));
    }
}
