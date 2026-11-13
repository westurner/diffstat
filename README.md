# diffstat

`diffstat` parses unified diffs and reports per-file additions and deletions. It can read a patch file or standard input, filter files by glob patterns, and render either a count table or Git-style diffstat bars.

## Usage

```sh
cargo run -p diffstat -- --file changes.diff
cargo run -p diffstat -- --file changes.diff --stat
cat changes.diff | cargo run -p diffstat -- --file -
```

Run `cargo run -p diffstat -- --help` for the current command synopsis.

## CLI Options

```text
Print per-file change counts from a unified diff

Usage: diffstat [OPTIONS] --file <PATCH>

Options:
  -f, --file <PATCH>         Unified diff file to read, or - for stdin
      --stat                 Print Git-style diffstat bars instead of the count table
      --stderr               Print file names to standard output and change counts to standard error [alias: --print-counts-to-stderr]
  -x, --exclude <PATTERN>    Exclude files whose path or basename matches PATTERN
  -X, --exclude-from <FILE>  Exclude files matching any pattern listed in FILE
  -i, --include <PATTERN>    Include only files whose path or basename matches PATTERN
  -I, --include-from <FILE>  Include files matching any pattern listed in FILE
      --color[=<WHEN>]       Colorize additions and deletions [default: auto] [possible values: always, never, auto]
  -h, --help                 Print help
```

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
