# Diffstat Agent Guidance

## Scope

This crate parses unified diffs and provides the `diffstat` CLI. Keep changes focused on this crate and preserve its existing library and CLI behavior unless a task explicitly requires a change.

## CLI and Documentation

- Keep `README.md`'s options block synchronized with `cargo run -p diffstat -- --help`.
- Preserve stdout as the default output. `--stderr` and `--print-counts-to-stderr` split file paths to stdout and counts to stderr.
- Keep include/exclude glob behavior and `FORCE_COLOR`/`NO_COLOR` precedence covered by CLI tests.
- Document user-visible option changes in `README.md`.

## Tests and Coverage

- Use `rstest` for focused parameterized cases and `insta` for stable output snapshots where appropriate.
- The code standard is 100% branch coverage. Exercise both outcomes of new conditional behavior.
- Run `cargo fmt --check -p diffstat` and `cargo test -p diffstat`.
- Verify branch coverage with `cargo +nightly llvm-cov -p diffstat --all-targets --branch --summary-only` and confirm all branches are covered.

## License

This crate is MIT-licensed. Keep the Cargo package metadata, `LICENSE`, and README license notice consistent.
