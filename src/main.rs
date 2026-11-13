use std::io::{self, Read};
use std::path::PathBuf;

use clap::Parser;
use diffstat::{Format, format, parse};

#[derive(Debug, Parser)]
#[command(about = "Print per-file change counts from a unified diff")]
struct Args {
    /// Unified diff file to read, or - for stdin.
    #[arg(short = 'f', long = "file", value_name = "PATCH")]
    file: String,

    /// Print Git-style diffstat bars instead of the count table.
    #[arg(long)]
    stat: bool,

    /// Print change counts to standard error instead of standard output.
    #[arg(long)]
    stderr: bool,
}

fn main() {
    if let Err(error) = run() {
        eprintln!("diffstat: {error}");
        std::process::exit(2);
    }
}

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
    let output = format(&parse(&patch), output_format);
    if args.stderr {
        eprint!("{output}");
    } else {
        print!("{output}");
    }
    Ok(())
}
