//! Turns a complete task directory into a task for Harbor, and loads the container images it needs.
//! nix/harbor.nix makes the images, and says where they and the templates are.

use std::{
    collections::HashMap,
    fs::{self, Permissions},
    io,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use anyhow::{Context, Result, bail, ensure};

use crate::{task::Task, video};

pub struct Options {
    /// Such as podman.
    pub engine: String,
    pub agent_hours: f64,
    pub refine_hours: f64,
    /// A submission for Harbor's oracle agent.
    pub solution: Option<PathBuf>,
}

/// What the agent's instructions call a console. Mostly as in videos, but a change here changes the prompt,
/// and runs with different prompts aren't comparable.
fn platform(console: &str, system: &str) -> &'static str {
    match console {
        "NES_US" => "NES",
        "SNES_US" | "SNES_EU" => "SNES",
        "SCD_JP" | "SCD_EU" => "Mega-CD (Sega CD)",
        "TG16_CD" => "TurboGrafx-16 with a CD drive",
        _ => video::platform(system).1,
    }
}

/// Lowercase letters and digits, with a dash between what other characters separate.
fn slug(id: &str) -> String {
    let id = id.to_lowercase();
    let words = id.split(|c: char| !c.is_ascii_lowercase() && !c.is_ascii_digit()).filter(|w| !w.is_empty());
    words.collect::<Vec<_>>().join("-")
}

/// Replace each @NAME@.
fn fill(template: &str, values: &HashMap<&str, String>) -> Result<String> {
    let (mut text, mut rest) = (String::new(), template);
    while let Some((before, after)) = rest.split_once('@') {
        text += before;
        match after.split_once('@') {
            Some((name, after)) if !name.is_empty() && name.bytes().all(|b| b.is_ascii_uppercase() || b == b'_') => {
                text += values.get(name).with_context(|| format!("a template has an unknown @{name}@"))?;
                rest = after;
            }
            _ => {
                text.push('@');
                rest = after;
            }
        }
    }
    Ok(text + rest)
}

/// Load an image made by Nix, unless it is there already. Its name includes a hash.
fn load(engine: &str, image: &str) -> Result<String> {
    let (name, script) = image.split_once('=').context("unusable list of images")?;
    let found = Command::new(engine).args(["image", "inspect", name]).stdout(Stdio::null()).stderr(Stdio::null())
        .status().with_context(|| format!("starting {engine}"))?;
    if !found.success() {
        let mut stream = Command::new(script).stdout(Stdio::piped()).spawn().with_context(|| script.to_string())?;
        let made = stream.stdout.take().context("no output")?;
        // Our own output stays free of the engine's messages.
        let loaded = Command::new(engine).arg("load").stdin(made).stdout(io::stderr()).status();
        let streamed = stream.wait()?;
        ensure!(loaded?.success() && streamed.success(), "could not load {name}");
    }
    Ok(name.into())
}

/// Copy what is in a folder, to one that exists.
fn copy_folder(from: &Path, to: &Path) -> Result<()> {
    for entry in fs::read_dir(from).with_context(|| from.display().to_string())? {
        let path = entry?.path();
        let target = to.join(path.file_name().context("a file without a name")?);
        if path.is_dir() {
            fs::create_dir(&target)?;
            copy_folder(&path, &target)?;
        } else {
            fs::copy(&path, &target).with_context(|| path.display().to_string())?;
        }
    }
    Ok(())
}

fn fill_folder(from: &Path, to: &Path, values: &HashMap<&str, String>, with_solution: bool) -> Result<()> {
    fs::create_dir(to)?;
    for entry in fs::read_dir(from).with_context(|| from.display().to_string())? {
        let entry = entry?;
        let (path, target) = (entry.path(), to.join(entry.file_name()));
        if !path.is_dir() {
            fs::write(&target, fill(&fs::read_to_string(&path)?, values).with_context(|| path.display().to_string())?)?;
        } else if with_solution || entry.file_name() != "solution" {
            fill_folder(&path, &target, values, with_solution)?;
        }
    }
    Ok(())
}

/// The images keep these modes, and the agent is not root.
fn open_to_all(folder: &Path) -> Result<()> {
    fs::set_permissions(folder, Permissions::from_mode(0o755))?;
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path.is_dir() {
            open_to_all(&path)?;
        } else {
            let mode = if path.extension().is_some_and(|e| e == "sh") { 0o755 } else { 0o644 };
            fs::set_permissions(&path, Permissions::from_mode(mode))?;
        }
    }
    Ok(())
}

fn env(name: &str) -> Result<PathBuf> {
    Ok(std::env::var_os(name).with_context(|| format!("no {name}: use `nix run .#harbor-export`"))?.into())
}

/// The result contains the ROM and BIOS.
pub fn export(directory: &Path, output: &Path, options: &Options) -> Result<()> {
    let (templates, images) = (env("ACE_HARBOR_TEMPLATES")?, env("ACE_HARBOR_IMAGES")?);
    // First what can be wrong, as loading images can take long.
    let task = Task::load(directory)?;
    if output.symlink_metadata().is_ok() {
        bail!("{} already exists", output.display());
    }
    if let Some(solution) = &options.solution {
        ensure!(solution.join("solve").is_file(), "{} has no `solve`", solution.display());
    }

    let images: HashMap<String, String> = serde_json::from_slice(&fs::read(images)?)?;
    let image = |name: &str| load(&options.engine, images.get(name).with_context(|| format!("no image for {name}"))?);
    let seconds = |hours: f64| (hours * 3600.0).to_string();
    let values = HashMap::from([
        ("GAME", task.rom_name.clone().filter(|name| !name.is_empty()).unwrap_or(task.title.clone())),
        ("PLATFORM", platform(task.console.name, task.platform()).into()),
        ("SYSTEM", task.system.name.into()),
        ("NAME", slug(&task.id)),
        ("AGENT_IMAGE", image(task.system.name)?),
        ("VERIFIER_IMAGE", image("verifier")?),
        ("PROXY_IMAGE", image("proxy")?),
        ("AGENT_TIMEOUT", seconds(options.agent_hours)),
        ("HOURS", options.agent_hours.to_string()),
        ("REFINE_TIMEOUT", seconds(options.refine_hours)),
        ("REFINE_HOURS", options.refine_hours.to_string()),
        // `solve` runs up to 7 times, and then the movies are played.
        ("VERIFIER_TIMEOUT", format!("{:.1}", 7.0 * task.solve_timeout as f64 + 7200.0)),
    ]);

    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent)?;
    }
    fill_folder(&templates, output, &values, options.solution.is_some())?;
    for container in ["environment", "tests", "tests/solver"] {
        let folder = output.join(container).join("task");
        fs::create_dir(&folder)?;
        // Only the files that the task names.
        for name in task.files.iter().map(String::as_str).chain(["task.json"]) {
            fs::copy(directory.join(name), folder.join(name)).with_context(|| name.to_string())?;
        }
    }
    if let Some(solution) = &options.solution {
        for stage in ["solve", "refine"] {
            let folder = output.join("steps").join(stage).join("solution/submission");
            fs::create_dir(&folder)?;
            copy_folder(solution, &folder)?;
        }
    }
    open_to_all(output)?;
    eprintln!("made {}. It contains the game: don't publish it, or run it in the cloud.", output.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_templates() {
        let values = HashMap::from([("GAME", "A@HOURS@".to_string()), ("HOURS", "12".to_string())]);
        assert_eq!(fill("me@x.org @GAME@: @HOURS@@HOURS@ @ @@", &values).unwrap(), "me@x.org A@HOURS@: 1212 @ @@");
        assert!(fill("@OTHER@", &values).is_err());
    }

    #[test]
    fn knows_each_system() {
        // Unknown ones would be called a Game Boy.
        for system in crate::systems::SYSTEMS.iter().filter(|s| s.name != "gameboy") {
            assert_ne!(platform(system.consoles[0], system.name), "Game Boy", "{} has no name in video.rs", system.name);
        }
    }

    #[test]
    fn makes_names() {
        assert_eq!(slug("nes/Some Game -- (USA)!"), "nes-some-game-usa");
    }
}
