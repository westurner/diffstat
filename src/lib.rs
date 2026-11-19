//! Parse unified diffs and render per-file change statistics.
//!
//! The parser recognizes unified diff file headers, hunk contents, and Git
//! binary-file markers. The resulting [`FileStat`] values can be rendered as
//! either a count table or Git-style diffstat output.

use std::fmt::Write as _;

use serde::Serialize;

/// Blob identifiers and optional mode from a Git `index` header.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct IndexMetadata {
    /// Old blob identifier.
    pub old_oid: String,
    /// New blob identifier.
    pub new_oid: String,
    /// Git file mode, when present.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
}

/// A header field from a Git format-patch email envelope.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FormatPatchHeader {
    /// Header field name, such as `From`, `Date`, or `Subject`.
    pub name: String,
    /// Header value, with continuation lines appended using newline separators.
    pub value: String,
}

/// Email-style metadata at the start of a `git format-patch` file.
///
/// `message` contains the commit message before the diff separator, without
/// trailing blank lines. The parser preserves header order and does not
/// validate the header values.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct FormatPatchMetadata {
    /// The mbox `From <commit> ...` envelope line.
    pub envelope: String,
    /// Ordered RFC-style header fields.
    pub headers: Vec<FormatPatchHeader>,
    /// Commit message body before the patch separator.
    pub message: String,
}

/// A grouped line range from the old or new version of a file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LineRange {
    /// `'-'` for deleted lines or `'+'` for added lines. (type)
    pub t: char,
    /// Old filename for the hunk.
    pub a: String,
    /// New filename for the hunk.
    pub b: String,
    /// First changed line, using one-based line numbering. (start)
    pub s: usize,
    /// Last changed line, inclusive. (end)
    pub e: usize,
    /// Actual changed diff lines, populated when requested. (diff)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub d: Option<String>,
}

/// Change counts and binary-file status for one file in a diff.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct FileStat {
    /// Path of the changed file, with Git's `a/` or `b/` prefix removed.
    pub path: String,
    /// Number of added lines in the file's diff hunks.
    pub additions: usize,
    /// Number of deleted lines in the file's diff hunks.
    pub deletions: usize,
    /// Whether the diff marks this file as binary.
    pub binary: bool,
    /// Git blob identifiers and mode from an `index` line, when present.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index: Option<IndexMetadata>,
    /// Old file modification timestamp from a GNU unified diff header.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old_timestamp: Option<String>,
    /// New file modification timestamp from a GNU unified diff header.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_timestamp: Option<String>,
    /// Grouped old and new line ranges, tagged with `'-'` or `'+'`.
    pub ranges: Vec<LineRange>,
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
    parse_with_options(input, false, false)
}

/// Parse unified diff text and optionally retain changed lines for each range.
///
/// When `show_actual_diffs` is true, each returned range's `d` field contains
/// its added or deleted diff lines. Patch metadata remains disabled; use
/// [`parse_with_options`] to enable Git index and GNU timestamp parsing.
pub fn parse_with_actual_diffs(input: &str, show_actual_diffs: bool) -> Vec<FileStat> {
    parse_with_options(input, show_actual_diffs, false)
}

/// Render a Git-style unified diff for one file's old and new contents.
///
/// `None` represents a missing side (file creation or deletion). Binary or
/// non-UTF-8 content is represented with Git's binary-file marker. Identical
/// contents produce an empty string.
pub fn unified_diff(path: &str, old: Option<&[u8]>, new: Option<&[u8]>) -> String {
    if old == new {
        return String::new();
    }

    let old_name = old
        .map(|_| format!("a/{path}"))
        .unwrap_or_else(|| "/dev/null".into());
    let new_name = new
        .map(|_| format!("b/{path}"))
        .unwrap_or_else(|| "/dev/null".into());
    let mut output = format!("diff --git a/{path} b/{path}\n");
    if old.is_none() {
        output.push_str("new file mode 100644\n");
    } else if new.is_none() {
        output.push_str("deleted file mode 100644\n");
    }

    let old_bytes = old.unwrap_or_default();
    let new_bytes = new.unwrap_or_default();
    let old_text = (!old_bytes.contains(&0))
        .then(|| std::str::from_utf8(old_bytes).ok())
        .flatten();
    let new_text = (!new_bytes.contains(&0))
        .then(|| std::str::from_utf8(new_bytes).ok())
        .flatten();
    if let (Some(old_text), Some(new_text)) = (old_text, new_text) {
        let diff = similar::TextDiff::from_lines(old_text, new_text);
        output.push_str(
            &diff
                .unified_diff()
                .context_radius(3)
                .header(&old_name, &new_name)
                .to_string(),
        );
    } else {
        output.push_str(&format!("Binary files {old_name} and {new_name} differ\n"));
    }
    output
}

/// Parse unified diff text with optional changed lines and patch metadata.
///
/// When `show_actual_diffs` is true, changed lines are retained in each range's
/// optional `d` field. When `parse_patch_metadata` is true, Git `index` lines
/// and GNU unified-diff timestamps are added to each file record. Both options
/// are disabled by [`parse`]. This function does not parse the email envelope
/// or commit message; use [`parse_format_patch_metadata`] for those fields.
///
/// # Arguments
///
/// * `input` - Unified diff text to parse.
/// * `show_actual_diffs` - Whether to retain changed lines in range records.
/// * `parse_patch_metadata` - Whether to parse Git index lines and timestamps.
pub fn parse_with_options(
    input: &str,
    show_actual_diffs: bool,
    parse_patch_metadata: bool,
) -> Vec<FileStat> {
    let mut files: Vec<FileStat> = Vec::new();
    let mut current: Option<usize> = None;
    let mut current_a: Option<String> = None;
    let mut current_b: Option<String> = None;
    let mut old_path: Option<String> = None;
    let mut old_timestamp: Option<String> = None;
    let mut git_header_pending = false;
    let mut in_hunk = false;
    let mut old_remaining = 0usize;
    let mut new_remaining = 0usize;
    let mut current_old_range = None;
    let mut current_new_range = None;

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
                    if let Some(range_index) = current_new_range {
                        append_actual_diff_line(&mut files[file_index].ranges[range_index], line);
                    }
                    new_remaining = new_remaining.saturating_sub(1);
                }
                '-' => {
                    files[file_index].deletions += 1;
                    if let Some(range_index) = current_old_range {
                        append_actual_diff_line(&mut files[file_index].ranges[range_index], line);
                    }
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
            current_a = tokens.first().map(|path| strip_git_prefix(path));
            current_b = tokens.get(1).map(|path| strip_git_prefix(path));
            current = tokens.get(1).map(|path| {
                let path = strip_git_prefix(path);
                files.push(FileStat::new(path));
                files.len() - 1
            });
            git_header_pending = current.is_some();
            old_path = None;
            old_timestamp = None;
            in_hunk = false;
            continue;
        }

        if line.starts_with("index ") {
            if parse_patch_metadata {
                if let (Some(file_index), Some(index_metadata)) = (current, parse_index_line(line))
                {
                    files[file_index].index = Some(index_metadata);
                }
            }
            continue;
        }

        if let Some(path) = line.strip_prefix("--- ") {
            let (_, timestamp) = header_path_and_timestamp(path);
            let path = header_path(path);
            current_a = Some(strip_git_prefix(&path));
            old_timestamp = parse_patch_metadata.then_some(timestamp).flatten();
            old_path = Some(path);
            in_hunk = false;
            continue;
        }

        if let Some(path) = line.strip_prefix("+++ ") {
            if let Some(old_path_value) = old_path.take() {
                let (_, timestamp) = header_path_and_timestamp(path);
                let new_path = header_path(path);
                current_b = Some(strip_git_prefix(&new_path));
                let new_timestamp = parse_patch_metadata.then_some(timestamp).flatten();
                let filename = if new_path == "/dev/null" {
                    old_path_value
                } else {
                    new_path
                };
                let index = if git_header_pending {
                    let index = current.expect("a pending Git header has a current file");
                    files[index].path = strip_git_prefix(&filename);
                    index
                } else {
                    files.push(FileStat::new(filename));
                    let index = files.len() - 1;
                    current = Some(index);
                    index
                };
                files[index].old_timestamp = old_timestamp.clone();
                files[index].new_timestamp = new_timestamp;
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

        if let Some((old_range, new_range)) = hunk_ranges(line) {
            if current.is_none() {
                if let Some(path) = old_path.take() {
                    files.push(FileStat::new(path));
                    let index = files.len() - 1;
                    current = Some(index);
                    files[index].old_timestamp = old_timestamp.clone();
                }
            }
            current_old_range = None;
            current_new_range = None;
            if let Some(index) = current {
                let old_name = current_a.as_deref().unwrap_or_default();
                let new_name = current_b.as_deref().unwrap_or_default();
                if let Some(range) =
                    old_range.line_range('-', show_actual_diffs, old_name, new_name)
                {
                    current_old_range = Some(push_grouped_range(&mut files[index].ranges, range));
                }
                if let Some(range) =
                    new_range.line_range('+', show_actual_diffs, old_name, new_name)
                {
                    current_new_range = Some(push_grouped_range(&mut files[index].ranges, range));
                }
                old_remaining = old_range.count;
                new_remaining = new_range.count;
                in_hunk = old_remaining > 0 || new_remaining > 0;
            }
        }
    }

    files
}

/// Parse the email envelope, headers, and commit message from a format-patch.
///
/// The first line must begin with `From `; otherwise this returns default
/// metadata. Header fields are kept in input order, continuation lines are
/// appended to the preceding field, and the message ends at the `---` patch
/// separator or the first `diff --git` line. The diff itself is not parsed.
pub fn parse_format_patch_metadata(input: &str) -> FormatPatchMetadata {
    let mut lines = input.lines().peekable();
    let envelope = if let Some(line) = lines.peek().filter(|line| line.starts_with("From ")) {
        let envelope = (*line).to_owned();
        lines.next();
        envelope
    } else {
        return FormatPatchMetadata::default();
    };

    let mut headers: Vec<FormatPatchHeader> = Vec::new();
    while let Some(line) = lines.next() {
        if line.is_empty() {
            break;
        }
        if line.starts_with([' ', '\t']) {
            if let Some(header) = headers.last_mut() {
                header.value.push('\n');
                header.value.push_str(line.trim());
            }
        } else if let Some((name, value)) = line.split_once(':') {
            headers.push(FormatPatchHeader {
                name: name.to_owned(),
                value: value.trim_start().to_owned(),
            });
        }
    }

    let mut message_lines = Vec::new();
    for line in lines {
        if line == "---" || line.starts_with("diff --git ") {
            break;
        }
        message_lines.push(line);
    }
    while message_lines.last().is_some_and(|line| line.is_empty()) {
        message_lines.pop();
    }

    FormatPatchMetadata {
        envelope,
        headers,
        message: message_lines.join("\n"),
    }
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

/// Render grouped old- and new-file line ranges, one line per changed file.
///
/// Each range uses inclusive, one-based `start..end` notation. Adjacent hunks
/// are merged by [`parse`], and zero-length sides are omitted.
pub fn format_grouped_line_ranges(files: &[FileStat]) -> String {
    format_grouped_line_ranges_with_options(files, false, false)
}

/// Render grouped ranges as TSV, optionally adding a header and actual diff lines.
///
/// The columns are `a`, `b`, `t`, `s`, and `e`; `d` is included when
/// `include_actual_diffs` is true. `include_header` controls whether the column
/// names are emitted. Returns an empty string when there are no ranges and no
/// header was requested.
///
/// # Arguments
///
/// * `files` - Parsed file statistics whose ranges should be rendered.
/// * `include_header` - Whether to prepend the TSV column names.
/// * `include_actual_diffs` - Whether to include changed lines in the `d` column.
pub fn format_grouped_line_ranges_with_options(
    files: &[FileStat],
    include_header: bool,
    include_actual_diffs: bool,
) -> String {
    if !include_header && !files.iter().any(|file| !file.ranges.is_empty()) {
        return String::new();
    }

    #[derive(Serialize)]
    struct TsvRange<'a> {
        a: &'a str,
        b: &'a str,
        t: char,
        s: usize,
        e: usize,
        #[serde(skip_serializing_if = "Option::is_none")]
        d: Option<&'a str>,
    }

    let mut writer = csv::WriterBuilder::new()
        .delimiter(b'\t')
        .has_headers(false)
        .from_writer(Vec::new());
    if include_header {
        if include_actual_diffs {
            writer.write_record(["a", "b", "t", "s", "e", "d"]).unwrap();
        } else {
            writer.write_record(["a", "b", "t", "s", "e"]).unwrap();
        }
    }
    for file in files {
        for range in &file.ranges {
            writer
                .serialize(TsvRange {
                    a: &range.a,
                    b: &range.b,
                    t: range.t,
                    s: range.s,
                    e: range.e,
                    d: include_actual_diffs.then(|| range.d.as_deref().unwrap_or_default()),
                })
                .unwrap();
        }
    }
    String::from_utf8(writer.into_inner().unwrap()).unwrap()
}

/// Render file paths separately from their change counts.
///
/// Returns `(paths, counts)`: `paths` contains one path per line, while
/// `counts` contains the selected table or stat layout and its summary. The
/// caller can route these strings to separate streams. Count formatting and
/// optional color match [`format_with_color`].
///
/// # Arguments
///
/// * `files` - File statistics to render.
/// * `output_format` - Table counts or Git-style stat bars.
/// * `color` - Whether to colorize text and summary counts.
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

/// Render Git-style rows and a summary, optionally coloring the counts and bars.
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

/// Append a proportional additions/deletions bar, capped at 50 characters.
///
/// No bar is written when the file has no changed lines.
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

/// Left-pad `text` to at least `width` characters, then append it with color.
fn write_aligned(output: &mut String, text: &str, width: usize, color: Option<&str>) {
    output.extend(std::iter::repeat_n(' ', width.saturating_sub(text.len())));
    write_colored(output, text, color);
}

/// Append text, wrapping it in an ANSI color sequence when `color` is set.
fn write_colored(output: &mut String, text: &str, color: Option<&str>) {
    if let Some(color) = color {
        write!(output, "\x1b[{color}m{text}\x1b[0m").unwrap();
    } else {
        output.push_str(text);
    }
}

/// Append file and line-count totals, using Git singular nouns when requested.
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

/// The starting line and line count for one side of a unified-diff hunk.
#[derive(Clone, Copy)]
struct HunkRange {
    /// One-based line number at which the range begins.
    start: usize,
    /// Number of lines on this side of the hunk.
    count: usize,
}

impl HunkRange {
    /// Convert this hunk side into an inclusive line range, omitting empty sides.
    fn line_range(self, t: char, show_actual_diffs: bool, a: &str, b: &str) -> Option<LineRange> {
        if self.count == 0 {
            None
        } else {
            Some(LineRange {
                t,
                a: a.to_owned(),
                b: b.to_owned(),
                s: self.start,
                e: self.start.saturating_add(self.count - 1),
                d: show_actual_diffs.then(String::new),
            })
        }
    }
}

/// Merge a range into the most recent matching range when they overlap or touch.
///
/// Returns the index of the merged or newly appended range.
fn push_grouped_range(ranges: &mut Vec<LineRange>, range: LineRange) -> usize {
    if let Some(index) = ranges.iter().rposition(|previous| {
        previous.t == range.t && previous.a == range.a && previous.b == range.b
    }) {
        if range.s <= ranges[index].e.saturating_add(1) {
            ranges[index].e = ranges[index].e.max(range.e);
            return index;
        }
    }
    let index = ranges.len();
    ranges.push(range);
    index
}

/// Append a changed diff line when actual-line capture is enabled for the range.
fn append_actual_diff_line(range: &mut LineRange, line: &str) {
    if let Some(diff) = range.d.as_mut() {
        if !diff.is_empty() {
            diff.push('\n');
        }
        diff.push_str(line);
    }
}

/// Parse the old and new ranges from a unified-diff hunk header.
fn hunk_ranges(line: &str) -> Option<(HunkRange, HunkRange)> {
    let mut parts = line.split_whitespace();
    if parts.next()? != "@@" {
        return None;
    }
    let old_range = parts.next()?.strip_prefix('-')?;
    let new_range = parts.next()?.strip_prefix('+')?;
    Some((parse_hunk_range(old_range)?, parse_hunk_range(new_range)?))
}

/// Parse a hunk range in `start` or `start,count` form; an omitted count is one.
fn parse_hunk_range(range: &str) -> Option<HunkRange> {
    let (start, count) = if let Some((start, count)) = range.split_once(',') {
        (start, count.parse().ok()?)
    } else {
        (range, 1)
    };
    Some(HunkRange {
        start: start.parse().ok()?,
        count,
    })
}

/// Remove a header timestamp and surrounding Git quoting from a file path.
fn header_path(path: &str) -> String {
    let path = header_path_and_timestamp(path).0;
    let tokens = split_quoted_tokens(&path);
    tokens.first().cloned().unwrap_or_else(|| path.to_owned())
}

/// Split a unified-diff file header into its path and optional tab-delimited timestamp.
fn header_path_and_timestamp(header: &str) -> (String, Option<String>) {
    match header.split_once('\t') {
        Some((path, timestamp)) => (path.to_owned(), Some(timestamp.to_owned())),
        None => (header.to_owned(), None),
    }
}

/// Parse a Git `index` line, rejecting missing or non-hexadecimal object IDs.
fn parse_index_line(line: &str) -> Option<IndexMetadata> {
    let value = line.strip_prefix("index ")?;
    let (oids, mode) = match value.split_once(' ') {
        Some((oids, mode)) => (oids, Some(mode.to_owned())),
        None => (value, None),
    };
    let (old_oid, new_oid) = oids.split_once("..")?;
    if old_oid.is_empty()
        || new_oid.is_empty()
        || !old_oid.bytes().all(|byte| byte.is_ascii_hexdigit())
        || !new_oid.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return None;
    }
    Some(IndexMetadata {
        old_oid: old_oid.to_owned(),
        new_oid: new_oid.to_owned(),
        mode,
    })
}

/// Extract the two paths from a `Binary files ... and ... differ` marker.
fn binary_paths(line: &str) -> Option<(&str, &str)> {
    let body = line
        .strip_prefix("Binary files ")?
        .strip_suffix(" differ")?;
    let (old_path, new_path) = body.rsplit_once(" and ")?;
    Some((old_path, new_path))
}

/// Remove one leading Git side prefix (`a/` or `b/`) from a path.
fn strip_git_prefix(path: &str) -> String {
    path.strip_prefix("a/")
        .or_else(|| path.strip_prefix("b/"))
        .unwrap_or(path)
        .to_owned()
}

/// Split Git-quoted path tokens on unquoted whitespace and unescape quoted characters.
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
    use super::{
        FileStat, Format, FormatPatchHeader, FormatPatchMetadata, IndexMetadata, LineRange, format,
        format_grouped_line_ranges, format_grouped_line_ranges_with_options,
        format_split_with_color, format_stat, format_table, format_with_color, parse,
        parse_format_patch_metadata, parse_with_actual_diffs, parse_with_options,
        push_grouped_range, split_quoted_tokens, unified_diff,
    };
    use rstest::rstest;

    fn file_stat(path: &str, additions: usize, deletions: usize, binary: bool) -> FileStat {
        FileStat {
            path: path.to_owned(),
            additions,
            deletions,
            binary,
            index: None,
            old_timestamp: None,
            new_timestamp: None,
            ranges: Vec::new(),
        }
    }

    #[test]
    fn generates_git_style_diffs_for_text_add_delete_and_binary_files() {
        assert!(unified_diff("same.txt", Some(b"same\n"), Some(b"same\n")).is_empty());

        let changed = unified_diff("edit.txt", Some(b"old\n"), Some(b"new\n"));
        assert!(changed.starts_with("diff --git a/edit.txt b/edit.txt\n"));
        assert!(changed.contains("--- a/edit.txt\n+++ b/edit.txt\n"));
        let parsed = parse(&changed);
        assert_eq!(parsed[0].additions, 1);
        assert_eq!(parsed[0].deletions, 1);
        assert!(format_stat(&parsed).contains("1 file changed, 1 insertion(+), 1 deletion(-)"));

        let added = unified_diff("new.txt", None, Some(b"new\n"));
        assert!(added.contains("new file mode 100644"));
        assert!(added.contains("--- /dev/null\n+++ b/new.txt\n"));
        let deleted = unified_diff("old.txt", Some(b"old\n"), None);
        assert!(deleted.contains("deleted file mode 100644"));
        assert!(deleted.contains("--- a/old.txt\n+++ /dev/null\n"));

        let binary = unified_diff("image.bin", Some(b"\0old"), Some(b"\0new"));
        assert!(binary.contains("Binary files a/image.bin and b/image.bin differ"));
        assert!(parse(&binary)[0].binary);
    }

    fn file_stat_with_ranges(
        path: &str,
        additions: usize,
        deletions: usize,
        binary: bool,
        old_ranges: &[(usize, usize)],
        new_ranges: &[(usize, usize)],
    ) -> FileStat {
        file_stat_with_named_ranges(
            path, additions, deletions, binary, path, path, old_ranges, new_ranges,
        )
    }

    fn file_stat_with_named_ranges(
        path: &str,
        additions: usize,
        deletions: usize,
        binary: bool,
        a: &str,
        b: &str,
        old_ranges: &[(usize, usize)],
        new_ranges: &[(usize, usize)],
    ) -> FileStat {
        let mut file = file_stat(path, additions, deletions, binary);
        file.ranges = old_ranges
            .iter()
            .map(|&(s, e)| LineRange {
                a: a.to_owned(),
                b: b.to_owned(),
                t: '-',
                s,
                e,
                d: None,
            })
            .chain(new_ranges.iter().map(|&(s, e)| LineRange {
                a: a.to_owned(),
                b: b.to_owned(),
                t: '+',
                s,
                e,
                d: None,
            }))
            .collect();
        file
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
                index: None,
                old_timestamp: None,
                new_timestamp: None,
                ranges: vec![
                    LineRange {
                        t: '-',
                        a: "old/source.txt".into(),
                        b: "new/source.txt".into(),
                        s: 1,
                        e: 2,
                        d: None,
                    },
                    LineRange {
                        t: '+',
                        a: "old/source.txt".into(),
                        b: "new/source.txt".into(),
                        s: 1,
                        e: 2,
                        d: None,
                    },
                ],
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
    fn parses_git_index_metadata_and_gnu_timestamps() {
        let git_patch = concat!(
            "diff --git a/file.txt b/file.txt\n",
            "index 83db48f..bf269f4 100644\n",
            "--- a/file.txt\n+++ b/file.txt\n",
            "@@ -1 +1 @@\n-old\n+new\n",
        );
        let git_file = parse_with_options(git_patch, false, true).remove(0);
        assert_eq!(
            git_file.index,
            Some(IndexMetadata {
                old_oid: "83db48f".into(),
                new_oid: "bf269f4".into(),
                mode: Some("100644".into()),
            })
        );
        assert_eq!(git_file.old_timestamp, None);
        assert_eq!(git_file.new_timestamp, None);
        assert!(parse(git_patch).remove(0).index.is_none());

        for index_line in [
            "index ..",
            "index ..bf269f4",
            "index 83db48f..",
            "index invalid..bf269f4",
            "index 83db48f..invalid",
        ] {
            let malformed_patch = format!(
                "diff --git a/file.txt b/file.txt\n{index_line}\n--- a/file.txt\n+++ b/file.txt\n"
            );
            assert!(
                parse_with_options(&malformed_patch, false, true)[0]
                    .index
                    .is_none(),
                "accepted malformed index line: {index_line}"
            );
        }

        let gnu_patch = concat!(
            "--- old/file.txt\t2026-11-13 18:00:00.000000000 -0500\n",
            "+++ new/file.txt\t2026-11-13 18:01:00.000000000 -0500\n",
            "@@ -1 +1 @@\n-old\n+new\n",
        );
        assert!(parse(gnu_patch).remove(0).old_timestamp.is_none());
        let gnu_file = parse_with_options(gnu_patch, false, true).remove(0);
        assert_eq!(gnu_file.path, "new/file.txt");
        assert_eq!(
            gnu_file.old_timestamp.as_deref(),
            Some("2026-11-13 18:00:00.000000000 -0500")
        );
        assert_eq!(
            gnu_file.new_timestamp.as_deref(),
            Some("2026-11-13 18:01:00.000000000 -0500")
        );

        let index_without_mode =
            "diff --git a/file.txt b/file.txt\nindex abc..def\n--- a/file.txt\n+++ b/file.txt\n";
        assert_eq!(
            parse_with_options(index_without_mode, false, true)[0]
                .index
                .as_ref()
                .unwrap()
                .mode,
            None
        );
        let malformed_index =
            "diff --git a/file.txt b/file.txt\nindex malformed\n--- a/file.txt\n+++ b/file.txt\n";
        assert_eq!(
            parse_with_options(malformed_index, false, true)[0].index,
            None
        );
    }

    #[test]
    fn parses_format_patch_envelope_headers_and_message() {
        let patch = concat!(
            "From abcdef1234567890 Mon Sep 17 00:00:00 2001\n",
            "From: Ada Example <ada@example.test>\n",
            "Date: Fri, 13 Nov 2026 18:00:00 -0500\n",
            "Subject: [PATCH] Add metadata parser\n",
            "X-Review: reviewed\n\tby maintainers\n",
            "\n",
            "Add index and timestamp metadata.\n",
            "Explain how file headers are parsed.\n",
            "\n",
            "---\n",
            " src/lib.rs | 2 +-\n",
            "diff --git a/src/lib.rs b/src/lib.rs\n",
        );
        assert_eq!(
            parse_format_patch_metadata(patch),
            FormatPatchMetadata {
                envelope: "From abcdef1234567890 Mon Sep 17 00:00:00 2001".into(),
                headers: vec![
                    FormatPatchHeader {
                        name: "From".into(),
                        value: "Ada Example <ada@example.test>".into(),
                    },
                    FormatPatchHeader {
                        name: "Date".into(),
                        value: "Fri, 13 Nov 2026 18:00:00 -0500".into(),
                    },
                    FormatPatchHeader {
                        name: "Subject".into(),
                        value: "[PATCH] Add metadata parser".into(),
                    },
                    FormatPatchHeader {
                        name: "X-Review".into(),
                        value: "reviewed\nby maintainers".into(),
                    },
                ],
                message: "Add index and timestamp metadata.\nExplain how file headers are parsed."
                    .into(),
            }
        );
        assert_eq!(
            parse_format_patch_metadata("--- a/file\n"),
            FormatPatchMetadata::default()
        );
        assert_eq!(
            parse_format_patch_metadata("From commit\n"),
            FormatPatchMetadata {
                envelope: "From commit".into(),
                ..FormatPatchMetadata::default()
            }
        );
    }

    #[test]
    fn parses_format_patch_folded_headers_and_diff_separator() {
        let patch = concat!(
            "From abcdef1234567890 Mon Sep 17 00:00:00 2001\n",
            " orphan continuation\n",
            "Malformed header\n",
            "Subject: patch title\n",
            "\tcontinued title\n",
            "\n",
            "Message body\n",
            "\n",
            "\n",
            "diff --git a/file.txt b/file.txt\n",
        );
        let metadata = parse_format_patch_metadata(patch);
        assert_eq!(metadata.headers.len(), 1);
        assert_eq!(metadata.headers[0].name, "Subject");
        assert_eq!(metadata.headers[0].value, "patch title\ncontinued title");
        assert_eq!(metadata.message, "Message body");

        let empty_message = parse_format_patch_metadata("From commit\n\n---\n");
        assert!(empty_message.headers.is_empty());
        assert!(empty_message.message.is_empty());

        let diff_separator = parse_format_patch_metadata(
            "From commit\nSubject: patch\n\nmessage\ndiff --git a/file b/file\n",
        );
        assert_eq!(diff_separator.message, "message");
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

    #[test]
    fn formats_split_table_counts_with_and_without_color() {
        let files = vec![
            file_stat("source.rs", 1, 1, false),
            file_stat("image.png", 0, 0, true),
        ];
        let (_, plain) = format_split_with_color(&files, Format::Table, false);
        let (_, colored) = format_split_with_color(&files, Format::Table, true);

        assert!(!plain.contains("\x1b["));
        assert!(colored.contains("\x1b[32m1\x1b[0m"));
        assert!(colored.contains("\x1b[31m1\x1b[0m"));
        let binary_row = colored.lines().nth(2).unwrap();
        assert!(binary_row.contains("binary"));
        assert!(!binary_row.contains("\x1b["));
        assert!(format_with_color(&files, Format::Table, true).contains("\x1b[32m1\x1b[0m"));
    }

    #[test]
    fn formats_empty_and_binary_split_stat_output() {
        assert_eq!(
            format_split_with_color(&[], Format::Stat, false),
            (String::new(), "No file changes found.\n".to_owned())
        );

        let files = vec![
            file_stat("source.rs", 1, 1, false),
            file_stat("image.png", 0, 0, true),
        ];
        let (paths, counts) = format_split_with_color(&files, Format::Stat, false);
        assert_eq!(paths, "source.rs\nimage.png\n");
        assert!(counts.contains("2 +-"));
        assert!(counts.contains("Bin\n"));
    }

    #[test]
    fn parses_and_groups_line_ranges() {
        let patch = concat!(
            "diff --git a/src/lib.rs b/src/lib.rs\n",
            "--- a/src/lib.rs\n+++ b/src/lib.rs\n",
            "@@ -1,2 +1,2 @@\n-a\n+b\n",
            "@@ -3 +3 @@\n-c\n+d\n",
            "@@ -8,2 +8,0 @@\n-e\n-f\n",
            "@@ -0,0 +12,2 @@\n+x\n+y\n",
        );
        let file = parse(patch).remove(0);

        assert_eq!(file.additions, 4);
        assert_eq!(file.deletions, 4);
        assert_eq!(
            file.ranges,
            vec![
                LineRange {
                    t: '-',
                    a: "src/lib.rs".into(),
                    b: "src/lib.rs".into(),
                    s: 1,
                    e: 3,
                    d: None,
                },
                LineRange {
                    t: '+',
                    a: "src/lib.rs".into(),
                    b: "src/lib.rs".into(),
                    s: 1,
                    e: 3,
                    d: None,
                },
                LineRange {
                    t: '-',
                    a: "src/lib.rs".into(),
                    b: "src/lib.rs".into(),
                    s: 8,
                    e: 9,
                    d: None,
                },
                LineRange {
                    t: '+',
                    a: "src/lib.rs".into(),
                    b: "src/lib.rs".into(),
                    s: 12,
                    e: 13,
                    d: None,
                },
            ]
        );
    }

    #[test]
    fn does_not_merge_ranges_with_different_filenames() {
        let mut ranges = vec![LineRange {
            t: '-',
            a: "old.txt".into(),
            b: "new.txt".into(),
            s: 1,
            e: 1,
            d: None,
        }];

        assert_eq!(
            push_grouped_range(
                &mut ranges,
                LineRange {
                    t: '-',
                    a: "other.txt".into(),
                    b: "new.txt".into(),
                    s: 2,
                    e: 2,
                    d: None,
                }
            ),
            1
        );
        assert_eq!(
            push_grouped_range(
                &mut ranges,
                LineRange {
                    t: '-',
                    a: "other.txt".into(),
                    b: "different.txt".into(),
                    s: 3,
                    e: 3,
                    d: None,
                }
            ),
            2
        );
        assert_eq!(ranges.len(), 3);
    }

    #[test]
    fn captures_actual_diff_lines_per_grouped_range() {
        let patch = concat!(
            "--- a/file.txt\n+++ b/file.txt\n",
            "@@ -1 +1 @@\n-old one\n+new one\n",
            "@@ -2 +2 @@\n-old two\n+new two\n",
        );
        let files = parse_with_actual_diffs(patch, true);

        assert_eq!(files[0].ranges[0].d.as_deref(), Some("-old one\n-old two"));
        assert_eq!(files[0].ranges[1].d.as_deref(), Some("+new one\n+new two"));
        assert!(parse(patch)[0].ranges.iter().all(|range| range.d.is_none()));
    }

    #[test]
    fn formats_grouped_line_ranges() {
        let mut files = parse(concat!(
            "diff --git a/src/lib.rs b/src/lib.rs\n",
            "--- a/src/lib.rs\n+++ b/src/lib.rs\n",
            "@@ -1,2 +1,2 @@\n-a\n+b\n",
            "@@ -3 +3 @@\n-c\n+d\n",
            "@@ -8,2 +8,0 @@\n-e\n-f\n",
            "@@ -0,0 +12,2 @@\n+x\n+y\n",
        ));
        files.push(file_stat_with_ranges(
            "deleted.rs",
            0,
            1,
            false,
            &[(5, 5)],
            &[],
        ));
        files.push(file_stat_with_ranges(
            "inserted.rs",
            1,
            0,
            false,
            &[],
            &[(9, 9)],
        ));
        files.push(file_stat("unchanged.rs", 0, 0, false));

        assert_eq!(
            format_grouped_line_ranges(&files),
            concat!(
                "src/lib.rs\tsrc/lib.rs\t-\t1\t3\n",
                "src/lib.rs\tsrc/lib.rs\t+\t1\t3\n",
                "src/lib.rs\tsrc/lib.rs\t-\t8\t9\n",
                "src/lib.rs\tsrc/lib.rs\t+\t12\t13\n",
                "deleted.rs\tdeleted.rs\t-\t5\t5\n",
                "inserted.rs\tinserted.rs\t+\t9\t9\n",
            )
        );
        assert_eq!(
            format_grouped_line_ranges_with_options(&files, true, false)
                .lines()
                .next(),
            Some("a\tb\tt\ts\te")
        );
        assert_eq!(
            format_grouped_line_ranges_with_options(&files, true, true)
                .lines()
                .next(),
            Some("a\tb\tt\ts\te\td")
        );
        assert_eq!(format_grouped_line_ranges(&[]), "");
        assert_eq!(
            format_grouped_line_ranges(&[file_stat("unchanged.rs", 0, 0, false)]),
            ""
        );
    }

    #[rstest]
    #[case::deleted_file(
        "--- a/deleted.txt\n+++ /dev/null\n@@ -1 +0,0 @@\n-removed\n",
        vec![file_stat_with_named_ranges(
            "a/deleted.txt",
            0,
            1,
            false,
            "deleted.txt",
            "/dev/null",
            &[(1, 1)],
            &[],
        )]
    )]
    #[case::new_git_file(
        "diff --git a/new.txt b/new.txt\n--- /dev/null\n+++ b/new.txt\n@@ -0,0 +1 @@\n+created\n",
        vec![file_stat_with_named_ranges(
            "new.txt",
            1,
            0,
            false,
            "/dev/null",
            "new.txt",
            &[],
            &[(1, 1)],
        )]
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
        vec![
            file_stat_with_ranges("image.bin", 1, 1, false, &[(1, 1)], &[(1, 1)]),
            file_stat("image.bin", 0, 0, true),
        ]
    )]
    #[case::hunk_after_old_path_only(
        "--- orphan.txt\n@@ -0,0 +1 @@\n+added\n",
        vec![file_stat_with_named_ranges(
            "orphan.txt",
            1,
            0,
            false,
            "orphan.txt",
            "",
            &[],
            &[(1, 1)],
        )]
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
        vec![file_stat_with_named_ranges(
            "new name.txt",
            1,
            0,
            false,
            "old name.txt",
            "new name.txt",
            &[],
            &[(1, 1)],
        )]
    )]
    #[case::context_and_no_newline_marker(
        "--- file.txt\n+++ file.txt\n@@ -1,2 +1,2 @@\n-old\n+new\n\\ No newline at end of file\n context\n",
        vec![file_stat_with_ranges("file.txt", 1, 1, false, &[(1, 2)], &[(1, 2)])]
    )]
    #[case::empty_hunk_line(
        "--- file.txt\n+++ file.txt\n@@ -1 +1 @@\n\n+ignored\n",
        vec![file_stat_with_ranges("file.txt", 0, 0, false, &[(1, 1)], &[(1, 1)])]
    )]
    #[case::addition_marker_on_zero_length_new_side(
        "--- file.txt\n+++ file.txt\n@@ -1 +0,0 @@\n+unexpected\n",
        vec![file_stat_with_ranges("file.txt", 1, 0, false, &[(1, 1)], &[])]
    )]
    #[case::deletion_marker_on_zero_length_old_side(
        "--- file.txt\n+++ file.txt\n@@ -0,0 +1 @@\n-unexpected\n",
        vec![file_stat_with_ranges("file.txt", 0, 1, false, &[], &[(1, 1)])]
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
