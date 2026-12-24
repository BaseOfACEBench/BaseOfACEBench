use std::{path::PathBuf, process::ExitCode};

use acekit::{grade, submission::Submission, task::{self, Task}};
use anyhow::{Context, Result};
use clap::Parser;
use serde_json::Value;

#[derive(Parser)]
#[command(name = "acekit")]
enum Command {
    /// Add your ROM and BIOS files to a task definition
    Prepare {
        /// Directory containing task.json
        definition: PathBuf,
        /// Task directory to create
        output: PathBuf,
        #[arg(long)]
        rom: PathBuf,
        /// For consoles that need one
        #[arg(long)]
        bios: Option<PathBuf>,
    },
    /// Test a submission with fresh random payloads
    Grade {
        /// Directory containing task.json
        task: PathBuf,
        /// Submission directory or tar file
        submission: PathBuf,
        /// Keep the payloads, movies and report
        #[arg(long, value_name = "DIR")]
        save: Option<PathBuf>,
    },
    /// Judge the movies that `grade --save` kept once more
    Recheck {
        task: PathBuf,
        /// Made by `grade --save`
        results: PathBuf,
    },
    /// Run a submission on a payload of your choice
    MakeMovie {
        task: PathBuf,
        submission: PathBuf,
        /// Machine code file
        payload: PathBuf,
        /// .bk2 file to write
        output: PathBuf,
    },
}

fn run() -> Result<bool> {
    match Command::parse() {
        Command::Prepare { definition, output, rom, bios } => {
            task::prepare(&definition, &output, &rom, bios.as_deref())?;
        }
        Command::Grade { task, submission, save } => {
            let report = grade::grade(&Task::load(&task)?, &submission, save.as_deref())?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            return Ok(report["solved"] == Value::Bool(true));
        }
        Command::Recheck { task, results } => {
            println!("{}", serde_json::to_string_pretty(&grade::recheck(&Task::load(&task)?, &results)?)?);
        }
        Command::MakeMovie { task, submission, payload, output } => {
            let (task, submission) = (Task::load(&task)?, Submission::load(&submission)?);
            let payload = submission.fit(std::fs::read(&payload)?, &task)?;
            let movie = submission.solve(&[&payload], &task)?.remove(0).context("solve did not produce a movie")?;
            std::fs::write(&output, movie)?;
        }
    }
    Ok(true)
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("{e:#}");
            ExitCode::FAILURE
        }
    }
}
