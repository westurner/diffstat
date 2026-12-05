# diffstat

`diffstat` parses unified diffs and reports per-file additions and deletions. It can read a patch file or standard input, filter files by glob patterns, and render either a count table or Git-style diffstat bars. Diff input and pattern files are parsed as bytes, preserving invalid UTF-8 instead of replacing it.

## Usage

```sh
cargo run -p diffstat -- --file changes.diff
cargo run -p diffstat -- --file changes.diff --stat
cargo run -p diffstat -- --file changes.diff --show-line-ranges
cargo run -p diffstat -- --file changes.diff --format json
cargo run -p diffstat -- --file changes.diff --format jsonlines --output changes.jsonl
cargo run -p diffstat -- --file changes.diff --format yaml --output changes.yaml
cargo run -p diffstat -- --file changes.patch --parse-patch --format json
cargo run -p diffstat -- --file changes.patch --parse-git-format-patch --format json
cat changes.diff | cargo run -p diffstat -- --file -
```

Run `cargo run -p diffstat -- --help` for the current command synopsis.

## CLI Options

```text
Print per-file change counts from a unified diff

Usage: diffstat [OPTIONS] --file <PATCH>

Options:
  -f, --file <PATCH>            Unified diff file to read, or - for stdin
      --stat                    Print Git-style diffstat bars instead of the count table
      --stderr                  Print file names to standard output and change counts to standard error [alias: --print-counts-to-stderr]
      --show-line-ranges        Append grouped old/new line ranges to text output
      --include-tsv-header      Include the a/b/t/s/e[/d] TSV header with line ranges
      --show-actual-diffs       Include changed diff lines in each line-range record
      --parse-patch             Parse Git index metadata and GNU unified-diff timestamps
      --parse-git-format-patch  Parse and include the email metadata at the top of a git format-patch
      --format <FORMAT>         Output encoding: text, json, jsonlines, or yaml [default: text] [possible values: text, json, jsonlines, yaml]
  -o, --output <FILE>           Write output to FILE instead of standard output
  -x, --exclude <PATTERN>       Exclude files whose path or basename matches PATTERN
  -X, --exclude-from <FILE>     Exclude files matching any pattern listed in FILE
  -i, --include <PATTERN>       Include only files whose path or basename matches PATTERN
  -I, --include-from <FILE>     Include files matching any pattern listed in FILE
      --color[=<WHEN>]          Colorize additions and deletions [default: auto] [possible values: always, never, auto]
  -h, --help                    Print help
```

`--show-line-ranges` appends a serde-generated TSV table with `a`, `b`, `t`, `s`, and `e` columns (`d` is added with `--show-actual-diffs`). By default the TSV header is omitted; `--include-tsv-header` adds it. Each row represents an inclusive, one-based range in diff order: `a` and `b` are the old and new filenames, with `/dev/null` for an absent side; `t` is `-` for deletions and `+` for additions; and `d` contains the actual changed diff lines when requested. Adjacent ranges of the same type and filenames are merged. JSON/YAML file records retain their file-level `path` and include the same `ranges` data.

Invalid UTF-8 is preserved in byte-oriented library results and JSON/YAML output. Valid byte strings serialize as ordinary strings; values containing invalid UTF-8 serialize as an object with a reversible `display` string and the exact `bytes` array. Human-readable text escapes invalid bytes as `%XX`; percent signs in the same value are escaped as `%25` so the display is reversible. Byte-oriented include/exclude pattern files match paths containing the same invalid bytes.

`--parse-patch` opts into per-file Git index metadata (`old_oid`, `new_oid`, and optional `mode`) and GNU unified-diff timestamps (`old_timestamp`, `new_timestamp`). `--parse-git-format-patch` implies `--parse-patch` and requires a format-patch `From <commit> ...` envelope. It also parses the ordered email headers and commit message. Text output places those fields before the diffstat; JSON and YAML wrap them with the file records, while JSON Lines emits a metadata record followed by file records. Neither option changes default output.

`--format json` writes a JSON array, `--format jsonlines` writes one JSON file record per line, and `--format yaml` writes a YAML sequence. Use `-o FILE` to write any format to a file instead of standard output. `--stderr` is available only for text output and keeps paths on stdout while sending counts and summaries to stderr.

Patterns use glob syntax and are matched against either the full parsed path or its basename. If any include patterns are supplied, a file must match at least one of them. Exclude patterns take precedence over includes.

## Color Environment

With `--color=auto` (the default), color is enabled when the output stream is a terminal, unless `NO_COLOR` is set to a nonempty value. A nonempty `FORCE_COLOR` value other than `0` enables color when `NO_COLOR` is unset. `NO_COLOR` takes precedence over `FORCE_COLOR` in auto mode. Explicit `--color=always` and `--color=never` override these environment settings.

## Test and Coverage Standard

The code standard is **100% branch coverage**. New or changed conditional behavior must have tests that exercise each branch outcome. Run the full diffstat suite and branch-coverage report with:

```sh
cargo test -p diffstat
cargo +nightly llvm-cov -p diffstat --all-targets --branch --summary-only
```

The coverage command requires the nightly Rust toolchain and `cargo-llvm-cov`.

## License

This crate is licensed under the MIT License. See [LICENSE](LICENSE).
