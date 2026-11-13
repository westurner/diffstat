use std::io::{self, IsTerminal, Read};
use std::path::PathBuf;

use clap::{Parser, ValueEnum};
use diffstat::{
    FileStat, Format, format_grouped_line_ranges_with_options, format_split_with_color,
    format_with_color, parse_with_actual_diffs,
};
use globset::{Glob, GlobSet, GlobSetBuilder};

#[derive(Debug, Parser)]
#[command(about = "Print per-file change counts from a unified diff")]
struct Args {
    /// Unified diff file to read, or - for stdin.
    #[arg(short = 'f', long = "file", value_name = "PATCH")]
    file: String,

    /// Print Git-style diffstat bars instead of the count table.
    #[arg(long)]
    stat: bool,

    /// Print file names to standard output and change counts to standard error.
    #[arg(long, visible_alias = "print-counts-to-stderr")]
    stderr: bool,

    /// Append grouped old/new line ranges to text output.
    #[arg(long)]
    show_line_ranges: bool,

    /// Include the a/b/t/s/e[/d] TSV header with line ranges.
    #[arg(long)]
    include_tsv_header: bool,

    /// Include changed diff lines in each line-range record.
    #[arg(long)]
    show_actual_diffs: bool,

    /// Output encoding: text, json, jsonlines, or yaml.
    #[arg(long, value_enum, default_value_t = OutputFormat::Text)]
    format: OutputFormat,

    /// Write output to FILE instead of standard output.
    #[arg(short, long, value_name = "FILE")]
    output: Option<PathBuf>,

    /// Exclude files whose path or basename matches PATTERN.
    #[arg(short = 'x', long, value_name = "PATTERN", action = clap::ArgAction::Append)]
    exclude: Vec<String>,

    /// Exclude files matching any pattern listed in FILE.
    #[arg(short = 'X', long, value_name = "FILE", action = clap::ArgAction::Append)]
    exclude_from: Vec<PathBuf>,

    /// Include only files whose path or basename matches PATTERN.
    #[arg(short = 'i', long, value_name = "PATTERN", action = clap::ArgAction::Append)]
    include: Vec<String>,

    /// Include files matching any pattern listed in FILE.
    #[arg(short = 'I', long, value_name = "FILE", action = clap::ArgAction::Append)]
    include_from: Vec<PathBuf>,

    /// Colorize additions and deletions.
    #[arg(
        long,
        value_enum,
        value_name = "WHEN",
        num_args = 0..=1,
        default_missing_value = "auto",
        default_value = "auto",
        require_equals = true
    )]
    color: ColorChoice,
}

#[derive(Clone, Copy, Debug, Default, ValueEnum)]
enum ColorChoice {
    Always,
    Never,
    #[default]
    Auto,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
enum OutputFormat {
    #[default]
    Text,
    Json,
    #[value(name = "jsonlines")]
    JsonLines,
    Yaml,
}

struct FileFilter {
    excludes: GlobSet,
    includes: Option<GlobSet>,
}

impl FileFilter {
    fn new(args: &Args) -> Result<Self, Box<dyn std::error::Error>> {
        let exclude_patterns = read_patterns(&args.exclude, &args.exclude_from)?;
        let include_patterns = read_patterns(&args.include, &args.include_from)?;
        let excludes = build_glob_set(&exclude_patterns)?;
        let includes = if include_patterns.is_empty() {
            None
        } else {
            Some(build_glob_set(&include_patterns)?)
        };

        Ok(Self { excludes, includes })
    }

    fn includes(&self, path: &str) -> bool {
        !matches_path(&self.excludes, path)
            && self
                .includes
                .as_ref()
                .is_none_or(|patterns| matches_path(patterns, path))
    }
}

fn read_patterns(
    inline: &[String],
    files: &[PathBuf],
) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let mut patterns = inline.to_vec();
    for path in files {
        let contents = std::fs::read_to_string(path)?;
        patterns.extend(
            contents
                .lines()
                .filter(|line| !line.trim().is_empty())
                .map(str::to_owned),
        );
    }
    Ok(patterns)
}

fn build_glob_set(patterns: &[String]) -> Result<GlobSet, Box<dyn std::error::Error>> {
    let mut builder = GlobSetBuilder::new();
    for pattern in patterns {
        builder.add(Glob::new(pattern)?);
    }
    Ok(builder.build()?)
}

fn matches_path(patterns: &GlobSet, path: &str) -> bool {
    patterns.is_match(path)
        || path
            .rsplit('/')
            .next()
            .is_some_and(|basename| patterns.is_match(basename))
}

fn main() {
    if let Err(error) = run() {
        eprintln!("diffstat: {error}");
        std::process::exit(2);
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    if args.stderr && args.output.is_some() {
        return Err("--stderr cannot be combined with --output".into());
    }
    if args.stderr && args.format != OutputFormat::Text {
        return Err("--stderr can only be used with --format text".into());
    }
    let file_filter = FileFilter::new(&args)?;
    let mut patch = String::new();
    if args.file == "-" {
        io::stdin().read_to_string(&mut patch)?;
    } else {
        patch = std::fs::read_to_string(PathBuf::from(args.file))?;
    }

    let output_format = if args.stat {
        Format::Stat
    } else {
        Format::Table
    };
    let mut files = parse_with_actual_diffs(&patch, args.show_actual_diffs);
    files.retain(|file| file_filter.includes(&file.path));
    let output_is_terminal = if args.output.is_some() {
        false
    } else if args.stderr {
        io::stderr().is_terminal()
    } else {
        io::stdout().is_terminal()
    };
    let color = color_enabled(
        args.color,
        output_is_terminal,
        std::env::var_os("FORCE_COLOR").is_some_and(|value| !value.is_empty() && value != "0"),
        std::env::var_os("NO_COLOR").is_some_and(|value| !value.is_empty()),
    );
    if args.format == OutputFormat::Text && args.stderr {
        let (paths, mut counts) = format_split_with_color(&files, output_format, color);
        if args.show_line_ranges {
            counts.push_str(&format_grouped_line_ranges_with_options(
                &files,
                args.include_tsv_header,
                args.show_actual_diffs,
            ));
        }
        print!("{paths}");
        eprint!("{counts}");
        return Ok(());
    }

    let output = match args.format {
        OutputFormat::Text => {
            let mut output = format_with_color(&files, output_format, color);
            if args.show_line_ranges {
                output.push_str(&format_grouped_line_ranges_with_options(
                    &files,
                    args.include_tsv_header,
                    args.show_actual_diffs,
                ));
            }
            output
        }
        OutputFormat::Json => {
            let mut output = serde_json::to_string_pretty(&files)?;
            output.push('\n');
            output
        }
        OutputFormat::JsonLines => serialize_json_lines(&files)?,
        OutputFormat::Yaml => serde_yaml::to_string(&files)?,
    };
    write_output(&output, args.output.as_deref())?;
    Ok(())
}

fn serialize_json_lines(files: &[FileStat]) -> Result<String, serde_json::Error> {
    let mut output = String::new();
    for file in files {
        output.push_str(&serde_json::to_string(file)?);
        output.push('\n');
    }
    Ok(output)
}

fn write_output(
    output: &str,
    path: Option<&std::path::Path>,
) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(path) = path {
        std::fs::write(path, output)?;
    } else {
        print!("{output}");
    }
    Ok(())
}

fn color_enabled(
    choice: ColorChoice,
    output_is_terminal: bool,
    force_color: bool,
    no_color: bool,
) -> bool {
    match choice {
        ColorChoice::Always => true,
        ColorChoice::Never => false,
        ColorChoice::Auto => {
            if no_color {
                false
            } else if force_color {
                true
            } else {
                output_is_terminal
            }
        }
    }
}
