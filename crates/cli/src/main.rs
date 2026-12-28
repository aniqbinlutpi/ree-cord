use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use clap::{Parser, Subcommand};
use ree_cord_capture::Recorder;
use ree_cord_core::edits::Edits;
use ree_cord_core::settings::Settings;
use ree_cord_render::Recording;

/// Screen recorder with auto zoom.
#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Record the primary monitor and the mouse until Ctrl+C
    Record {
        /// New folder for the recording
        #[arg(long)]
        out: PathBuf,
        /// Stop after this many seconds
        #[arg(long)]
        seconds: Option<f64>,
    },
    /// Turn a recording into a finished video
    Render {
        /// Folder made by `record`
        recording: PathBuf,
        /// Video file to write (replaced if it exists)
        #[arg(long)]
        out: PathBuf,
        /// Settings to use instead of `settings.json` in the recording
        #[arg(long)]
        settings: Option<PathBuf>,
        /// Do not zoom
        #[arg(long)]
        no_zoom: bool,
    },
}

fn main() -> Result<()> {
    ree_cord_capture::enable_dpi_awareness();
    match Cli::parse().command {
        Command::Record { out, seconds } => record(out, seconds),
        Command::Render { recording, out, settings, no_zoom } => {
            render(&recording, &out, settings, no_zoom)
        }
    }
}

fn record(out: PathBuf, seconds: Option<f64>) -> Result<()> {
    let limit = seconds.map(Duration::try_from_secs_f64).transpose()?;
    let (sender, receiver) = mpsc::channel();
    ree_cord_capture::allow_ctrl_c();
    ctrlc::set_handler(move || {
        let _ = sender.send(());
    })?;

    let recorder = Recorder::start(&out)?;
    let started = Instant::now();
    println!("Recording the screen and mouse. Press Ctrl+C to stop.");
    let mut failed = false;
    while !failed && limit.is_none_or(|limit| started.elapsed() < limit) {
        match receiver.recv_timeout(Duration::from_millis(50)) {
            Err(RecvTimeoutError::Timeout) => failed = recorder.has_failed(),
            _ => break,
        }
    }

    let (project, skipped) = recorder.stop()?;
    if skipped > 0 {
        eprintln!("warning: this computer was too slow and skipped {skipped} frames");
    }
    println!("Saved {:.1} s to {}", project.duration, out.display());
    if failed {
        bail!("screen capture ended early; the recording is saved up to that point");
    }
    Ok(())
}

fn render(recording: &Path, out: &Path, settings: Option<PathBuf>, no_zoom: bool) -> Result<()> {
    if !recording.join("project.json").exists() {
        bail!("{} is not a finished recording", recording.display());
    }
    let settings = match settings {
        Some(path) => Settings::load(&path)?,
        None => {
            let settings = Settings::of_recording(recording)?;
            settings.save(recording)?; // so there is a file to edit
            settings
        }
    };

    let started = Instant::now();
    let mut shown = 0;
    let recording = Recording::load(recording)?;
    let edits = if no_zoom {
        Edits { zooms: Some(Vec::new()), ..Edits::load(&recording.dir)? }
    } else {
        Edits::load(&recording.dir)?
    };
    ree_cord_render::render(&recording, &settings, &edits, out, |done| {
        let percent = (done * 100.0) as u32;
        if percent > shown {
            shown = percent;
            print!("\rRendering {percent}%");
            let _ = std::io::stdout().flush();
        }
        true
    })?;
    println!("\rSaved {} in {:.1} s", out.display(), started.elapsed().as_secs_f64());
    Ok(())
}
