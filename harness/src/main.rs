use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use clap::Parser;
use draugr_harness::{Runner, StageFile};

/// Check your tutorial program against its stages.
#[derive(Debug, Parser)]
#[command(version)]
struct Cli {
    /// Tutorial number (for example 1) or path to its folder
    tutorial: String,
    /// Path to your compiled program
    #[arg(long, required_unless_present = "list")]
    bin: Option<PathBuf>,
    /// Run stages up to and including this id
    #[arg(long)]
    stage: Option<String>,
    /// List the stages and exit
    #[arg(long)]
    list: bool,
    /// Seconds allowed for each step
    #[arg(long, default_value_t = 5, value_parser = clap::value_parser!(u64).range(1..))]
    timeout: u64,
    /// Folder holding the tutorials
    #[arg(long, default_value = "tutorials")]
    tutorials_dir: PathBuf,
}

fn find_tutorial(root: &Path, wanted: &str) -> Result<PathBuf> {
    let Ok(number) = wanted.parse::<u32>() else {
        return Ok(PathBuf::from(wanted));
    };
    let prefix = format!("{number:02}-");
    let entries =
        std::fs::read_dir(root).with_context(|| format!("cannot read {}", root.display()))?;
    for entry in entries {
        let entry = entry?;
        if entry.file_name().to_string_lossy().starts_with(&prefix) {
            return Ok(entry.path());
        }
    }
    bail!("no tutorial {number} in {}", root.display())
}

fn run(cli: &Cli) -> Result<bool> {
    let path = find_tutorial(&cli.tutorials_dir, &cli.tutorial)?.join("stages.toml");
    let text = std::fs::read_to_string(&path)
        .with_context(|| format!("cannot read {}", path.display()))?;
    let file: StageFile =
        toml::from_str(&text).with_context(|| format!("invalid {}", path.display()))?;

    if cli.list {
        for stage in &file.stages {
            println!("{:<12} {}", stage.id, stage.title);
        }
        return Ok(true);
    }

    let last = match &cli.stage {
        Some(id) => file
            .stages
            .iter()
            .position(|s| &s.id == id)
            .with_context(|| format!("no stage {id:?}; try --list"))?,
        None => file.stages.len().saturating_sub(1),
    };
    let bin = cli.bin.as_ref().context("--bin is required")?;
    let bin = bin
        .canonicalize()
        .with_context(|| format!("cannot find program {}", bin.display()))?;
    let runner = Runner::new(bin, Duration::from_secs(cli.timeout));

    println!("{}", file.name);
    for stage in file.stages.iter().take(last + 1) {
        println!("\n[{}] {}", stage.id, stage.title);
        for test in &stage.tests {
            match runner.run(test) {
                Ok(()) => println!("  ok    {}", test.name),
                Err((step, failure)) => {
                    println!("  FAIL  {} (step {step})\n{failure}", test.name);
                    return Ok(false);
                }
            }
        }
    }
    println!("\nAll checks passed.");
    Ok(true)
}

fn main() -> ExitCode {
    match run(&Cli::parse()) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::from(2)
        }
    }
}
