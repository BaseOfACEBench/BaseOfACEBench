//! Upload a rendered solve to YouTube.

use std::{path::PathBuf, process::ExitCode, time::Duration};

use anyhow::{Context, Result, anyhow, ensure};
use clap::Parser;
use reqwest::{blocking::Client, redirect::Policy};

#[cfg(test)]
mod pretend;
mod sign_in;
mod solves;
mod text;
mod youtube;

/// Upload a rendered solve to YouTube.
///
/// Without --upload this only shows what would be published. Uploads are private unless you say
/// otherwise. The solve must already be in the public solves repo, and the description links to it.
#[derive(Parser)]
#[command(name = "ace-upload")]
struct Args {
    /// Made by `acekit render` from a results directory
    #[arg(required_unless_present = "check_sign_in")]
    video: Option<PathBuf>,
    /// Who made the exploit; default: what the video says
    #[arg(long)]
    by: Option<String>,
    /// Default: the day it was graded (UTC)
    #[arg(long, value_name = "YYYY-MM-DD")]
    solved_on: Option<String>,
    /// Put [WR] at the start of the title
    #[arg(long)]
    world_record: bool,
    #[arg(long, value_parser = ["private", "unlisted", "public"], default_value = "private")]
    privacy: String,
    /// Really upload
    #[arg(long)]
    upload: bool,
    /// Only say whether the last sign-in still works
    #[arg(long, exclusive = true)]
    check_sign_in: bool,
}

/// Why a request failed, without its address, which can hold a secret.
fn problem(error: &reqwest::Error) -> String {
    if let Some(status) = error.status() {
        return status.to_string();
    }
    // The innermost cause says the most. Only the outermost knows the address.
    let causes = std::iter::successors(std::error::Error::source(error), |e| e.source());
    causes.last().map_or("the request failed".into(), ToString::to_string)
}

fn client() -> Result<Client> {
    Ok(Client::builder().user_agent("ace-upload").connect_timeout(Duration::from_secs(30))
        .timeout(Duration::from_secs(3600)) // For each part of a video.
        .redirect(Policy::none()) // YouTube uses 308 for something else.
        .build()?)
}

fn run() -> Result<()> {
    let args = Args::parse();
    let client = client()?;
    let account = sign_in::Account { client: &client, folder: sign_in::default_folder()? };
    if args.check_sign_in {
        account.renew()?.context("not signed in: the next --upload will open a browser")?;
        println!("signed in");
        return Ok(());
    }
    let path = args.video.context("which video?")?;
    let sidecar = path.with_extension("json");
    let sidecar = std::fs::read(&sidecar).with_context(|| sidecar.display().to_string())?;
    let video: text::Sidecar = serde_json::from_slice(&sidecar).context("unusable .json file next to the video")?;
    let bytes = std::fs::metadata(&path).with_context(|| path.display().to_string())?.len();
    ensure!(bytes == video.video_bytes, "the video does not match its .json file: render it again");

    let public = Client::builder().user_agent("ace-upload").timeout(Duration::from_secs(60)).build()?;
    let folder = solves::download(&public).and_then(|archive| solves::find(&archive, &video));
    if args.upload && let Err(e) = &folder {
        return Err(anyhow!("not uploaded: {e:#}"));
    }
    let url = folder.as_ref().ok().map(|f| format!("{}/tree/main/{f}", solves::REPO));
    let (title, description) = text::compose(&video, &text::Options {
        by: args.by.as_deref(), solved_on: args.solved_on.as_deref(), world_record: args.world_record, solve_url: url.as_deref(),
    })?;
    println!("{title}\n\n{description}\n");
    if text::chapters(&video).is_empty() {
        eprintln!("note: too short for YouTube chapters");
    }
    if video.info.is_none() {
        eprintln!("note: the submission has no usable video.json, so no method or credits");
    }
    if video.rom_name.is_none() || video.region.is_none() {
        eprintln!("note: the task does not give the ROM's No-Intro name and region");
    }
    if video.start_frame > 0 {
        eprintln!("note: this is a clip, not the whole run");
    }
    let folder = match folder {
        Ok(folder) if args.upload => folder,
        folder => {
            if let Err(e) = folder {
                eprintln!("note: --upload will refuse this: {e:#}");
            }
            eprintln!("Not uploaded. Add --upload to upload it as {}.", args.privacy);
            return Ok(());
        }
    };
    let token = account.token()?;
    let body = youtube::request_body(&title, &description, &video, &args.privacy);
    let made = youtube::Upload::new(&client, &token).run(&path, &body, |percent| eprint!("\ruploaded {percent}%"))?;
    eprintln!();
    println!("https://youtu.be/{} ({})", made["id"].as_str().context("YouTube gave no video id")?,
        made["status"]["privacyStatus"].as_str().unwrap_or("unknown privacy"));
    eprintln!("Now set video_url in {folder}/solve.json and run ./solves.py index there.");
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e:#}");
            ExitCode::FAILURE
        }
    }
}
