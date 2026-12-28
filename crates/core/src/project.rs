//! The recording folder: `screen.mp4`, `events.jsonl` and `project.json`.

use std::fs::{self, File};
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

const VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub version: u32,
    /// Size of the recorded monitor in physical pixels.
    pub width: u32,
    pub height: u32,
    /// Display scaling of the recorded monitor (1.0 = 100%).
    pub scale: f64,
    /// Seconds from the first video frame until recording stopped. The video
    /// itself can be shorter, because a still screen produces no frames.
    pub duration: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EventKind {
    Move,
    Down,
    Up,
}

/// One mouse event. `t` is seconds since the first video frame; `x` and `y`
/// are physical pixels from the top-left corner of the recorded monitor.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub t: f64,
    pub kind: EventKind,
    pub x: f64,
    pub y: f64,
}

impl Project {
    pub fn new(width: u32, height: u32, scale: f64, duration: f64) -> Self {
        Self { version: VERSION, width, height, scale, duration }
    }

    pub fn video_path(dir: &Path) -> PathBuf {
        dir.join("screen.mp4")
    }

    pub fn save(&self, dir: &Path, events: &[Event]) -> Result<()> {
        let mut out = BufWriter::new(File::create(dir.join("events.jsonl"))?);
        for event in events {
            serde_json::to_writer(&mut out, event)?;
            out.write_all(b"\n")?;
        }
        out.flush()?;
        // Written last: its presence means the recording is complete.
        fs::write(dir.join("project.json"), serde_json::to_string_pretty(self)?)?;
        Ok(())
    }

    pub fn load(dir: &Path) -> Result<(Self, Vec<Event>)> {
        let path = dir.join("project.json");
        let text = fs::read_to_string(&path)
            .with_context(|| format!("{} is not a finished recording", dir.display()))?;
        let project: Self =
            serde_json::from_str(&text).with_context(|| format!("reading {}", path.display()))?;
        ensure!(project.version == VERSION, "unsupported project version {}", project.version);

        let path = dir.join("events.jsonl");
        let file = File::open(&path).with_context(|| format!("opening {}", path.display()))?;
        let mut events = Vec::new();
        for (index, line) in BufReader::new(file).lines().enumerate() {
            let event = serde_json::from_str(&line?)
                .with_context(|| format!("{} line {}", path.display(), index + 1))?;
            events.push(event);
        }
        Ok((project, events))
    }
}
