//! Command-line interface for rendering statistics from a unified diff.

use std::io::{self, Read};
use std::path::PathBuf;

use clap::Parser;
use diffstat::{Format, format, parse};

#[derive(Debug, Parser)]
#[command(about = "Print per-file change counts from a unified diff")]
/// Command-line options for selecting the patch and output layout.
struct Args {
    /// Unified diff file to read, or - for stdin.
    #[arg(short = 'f', long = "file", value_name = "PATCH")]
    file: String,

    /// Print Git-style diffstat bars instead of the count table.
    #[arg(long)]
    stat: bool,
}

/// Parse command-line arguments and run the diffstat command.
fn main() {
    if let Err(error) = run() {
        eprintln!("diffstat: {error}");
        std::process::exit(2);
    }
}

/// Read the requested patch, format its statistics, and print the result.
///
/// A file argument of `-` reads the patch from standard input; other values
/// are treated as paths to UTF-8 patch files.
fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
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
    print!("{}", format(&parse(&patch), output_format));
    Ok(())
}
