//! Everything that can be tuned without changing code.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::edits::write_file;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub zoom: Zoom,
    pub cursor: Cursor,
    pub frame: Frame,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Zoom {
    pub enabled: bool,
    /// Magnification while zoomed in.
    pub level: f64,
    /// Seconds before the first click at which zooming in starts.
    pub lead: f64,
    /// Seconds before a later click at which the camera starts moving to it.
    pub pan_lead: f64,
    /// Seconds to stay zoomed after the last click.
    pub hold: f64,
    /// Clicks closer together than this many seconds share one zoom.
    pub merge: f64,
    /// The camera follows when the cursor enters this outer part of the view.
    pub margin: f64,
    /// Spring speeds: higher is quicker.
    pub zoom_speed: f64,
    pub pan_speed: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Cursor {
    /// Size compared to the normal Windows cursor.
    pub size: f64,
    /// Seconds of movement to average over. 0 keeps the raw movement.
    pub smoothing: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    /// Space around the recording, as a fraction of the video height.
    pub padding: f64,
    /// Corner radius, as a fraction of the video height.
    pub radius: f64,
    /// Background gradient from top-left to bottom-right (red, green, blue).
    pub background: [[u8; 3]; 2],
}

impl Default for Zoom {
    fn default() -> Self {
        Self {
            enabled: true,
            level: 1.5,
            lead: 0.3,
            pan_lead: 0.8,
            hold: 2.0,
            merge: 4.0,
            margin: 0.2,
            zoom_speed: 8.0,
            pan_speed: 8.0,
        }
    }
}

impl Default for Cursor {
    fn default() -> Self {
        Self { size: 1.5, smoothing: 0.06 }
    }
}

impl Default for Frame {
    fn default() -> Self {
        Self {
            width: 1920,
            height: 1080,
            padding: 0.06,
            radius: 0.015,
            background: [[94, 114, 235], [255, 145, 144]],
        }
    }
}

impl Settings {
    pub fn load(path: &Path) -> Result<Self> {
        let text =
            fs::read_to_string(path).with_context(|| format!("opening {}", path.display()))?;
        serde_json::from_str(&text).with_context(|| format!("reading {}", path.display()))
    }

    /// Settings of the recording in `dir`, or the defaults if it has none.
    pub fn of_recording(dir: &Path) -> Result<Self> {
        let path = dir.join("settings.json");
        if path.exists() { Self::load(&path) } else { Ok(Self::default()) }
    }

    pub fn save(&self, dir: &Path) -> Result<()> {
        write_file(&dir.join("settings.json"), self)
    }

    pub fn check(&self) -> Result<()> {
        let Self { zoom, cursor, frame } = self;
        ensure!((1.0..=8.0).contains(&zoom.level), "zoom.level must be from 1 to 8");
        ensure!((0.0..0.5).contains(&zoom.margin), "zoom.margin must be from 0 to below 0.5");
        ensure!(zoom.zoom_speed > 0.0 && zoom.pan_speed > 0.0, "zoom speeds must be above 0");
        let times = [zoom.lead, zoom.pan_lead, zoom.hold, zoom.merge];
        ensure!(times.iter().all(|t| *t >= 0.0), "zoom times cannot be negative");
        ensure!((0.0..=1.0).contains(&cursor.smoothing), "cursor.smoothing must be from 0 to 1");
        ensure!((0.1..=10.0).contains(&cursor.size), "cursor.size must be from 0.1 to 10");
        ensure!((0.0..0.4).contains(&frame.padding), "frame.padding must be from 0 to below 0.4");
        ensure!((0.0..=0.5).contains(&frame.radius), "frame.radius must be from 0 to 0.5");
        let even = |size: u32| (16..=8192).contains(&size) && size.is_multiple_of(2);
        ensure!(even(frame.width) && even(frame.height), "video size must be even, 16 to 8192");
        Ok(())
    }
}

#[cfg(test)]
impl Zoom {
    /// Fixed values for tests, so that tuning the defaults does not break them.
    pub fn for_tests() -> Self {
        Self { level: 1.8, hold: 1.5, merge: 2.5, ..Self::default() }
    }
}
