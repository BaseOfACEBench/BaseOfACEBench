use std::{path::PathBuf, process::ExitCode};

use acekit::{grade, harbor, render, submission::Submission, task::{self, Task}};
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
        /// All files of the game, if it has several, such as discs with .cue files
        #[arg(long, required = true, num_args = 1..)]
        rom: Vec<PathBuf>,
        /// If the task names one. For the DS: --bios ARM9 --bios ARM7 --bios FIRMWARE
        #[arg(long)]
        bios: Vec<PathBuf>,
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
    /// Make an annotated video of a movie
    Render(Render),
    /// Turn a complete task into one for Harbor. The result contains the ROM and BIOS
    HarborExport(HarborExport),
}

#[derive(clap::Args)]
struct Render {
    task: PathBuf,
    /// .bk2 file, or a directory made by `grade --save`
    movie: PathBuf,
    /// Video file to write (.mp4)
    output: PathBuf,
    /// Payload file, to show it arriving and running
    #[arg(long, requires = "payload_addr")]
    payload: Option<PathBuf>,
    /// Such as 0xD000
    #[arg(long, value_parser = address)]
    payload_addr: Option<u32>,
    /// Skip ahead: long movies take a long time to render
    #[arg(long, default_value_t = 0, value_name = "FRAME")]
    start: usize,
    /// Made by `grade --save` for the same solve, to publish a movie with your own payload
    #[arg(long, value_name = "DIR")]
    results: Option<PathBuf>,
    /// Who made the exploit, to show in the video
    #[arg(long)]
    by: Option<String>,
    /// Frames drawn by one process
    #[arg(long, default_value_t = 3000, value_name = "FRAMES")]
    segment: usize,
}

#[derive(clap::Args)]
struct HarborExport {
    /// Made by `acekit prepare`, or a homebrew task
    task: PathBuf,
    /// Harbor task directory to create
    output: PathBuf,
    #[arg(long, value_parser = ["podman", "docker"], default_value = "podman")]
    engine: String,
    /// For the first stage, which ends at the first solve
    #[arg(long, default_value_t = 12.0, value_name = "HOURS")]
    agent_hours: f64,
    /// For making the solve faster
    #[arg(long, default_value_t = 4.0, value_name = "HOURS")]
    refine_hours: f64,
    /// Include this submission directory for Harbor's oracle agent, to test the setup
    #[arg(long, value_name = "SUBMISSION")]
    solution: Option<PathBuf>,
}

fn address(text: &str) -> Result<u32, String> {
    task::parse_hex(text).and_then(|a| a.try_into().ok()).ok_or_else(|| "not an address".into())
}

fn run() -> Result<bool> {
    match Command::parse() {
        Command::Prepare { definition, output, rom, bios } => {
            task::prepare(&definition, &output, &rom, &bios)?;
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
        Command::Render(r) => {
            let source = render::Source::load(&r.movie, r.payload.as_deref().zip(r.payload_addr))?;
            let options = render::Options { start: r.start, segment: r.segment, results: r.results, by: r.by };
            println!("{}", render::render(&Task::load(&r.task)?, source, &r.output, &options)?);
        }
        Command::HarborExport(e) => {
            let options = harbor::Options {
                engine: e.engine, agent_hours: e.agent_hours, refine_hours: e.refine_hours, solution: e.solution,
            };
            harbor::export(&e.task, &e.output, &options)?;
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
