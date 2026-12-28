//! What the user changed in the editor: `edits.json`. The recording itself is
//! never changed.

use std::fs;
use std::ops::Range;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::zoom::{Segment, Target};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Edits {
    /// Replaces the automatic zooms. `None` keeps them.
    pub zooms: Option<Vec<Segment>>,
    /// The part to export, in seconds. `None` exports everything.
    pub trim: Option<Trim>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Trim {
    pub start: f64,
    pub end: f64,
}

/// Writes a file so that a crash leaves either the old or the new version.
pub fn write_file(path: &Path, value: &impl Serialize) -> Result<()> {
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, serde_json::to_string_pretty(value)?)
        .and_then(|()| fs::rename(&temporary, path))
        .with_context(|| format!("saving {}", path.display()))
}

impl Edits {
    /// Edits of the recording in `dir`; none if it was never edited.
    pub fn load(dir: &Path) -> Result<Self> {
        let path = dir.join("edits.json");
        if !path.exists() {
            return Ok(Self::default());
        }
        let text =
            fs::read_to_string(&path).with_context(|| format!("opening {}", path.display()))?;
        serde_json::from_str(&text).with_context(|| format!("reading {}", path.display()))
    }

    pub fn save(&self, dir: &Path) -> Result<()> {
        write_file(&dir.join("edits.json"), self)
    }

    pub fn check(&self) -> Result<()> {
        for zoom in self.zooms.iter().flatten() {
            ensure!(zoom.start >= 0.0 && zoom.end > zoom.start, "a zoom must end after it starts");
            ensure!((1.0..=8.0).contains(&zoom.level), "a zoom level must be from 1 to 8");
            if let Target::Fixed { x, y } = zoom.target {
                ensure!(x.is_finite() && y.is_finite(), "a zoom point must be a number");
            }
        }
        if let Some(trim) = self.trim {
            ensure!(trim.start >= 0.0 && trim.end > trim.start, "nothing is left after trimming");
        }
        Ok(())
    }

    /// The video frames to export, out of `total`. Never empty.
    pub fn frames(&self, total: usize, fps: f64) -> Range<usize> {
        let Some(trim) = self.trim else { return 0..total };
        let start = ((trim.start * fps).round() as usize).min(total.saturating_sub(1));
        start..((trim.end * fps).round() as usize).clamp(start + 1, total.max(start + 1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trimmed(start: f64, end: f64) -> Edits {
        Edits { trim: Some(Trim { start, end }), ..Edits::default() }
    }

    #[test]
    fn trimming_never_leaves_the_recording_or_nothing() {
        assert_eq!(Edits::default().frames(600, 60.0), 0..600);
        assert_eq!(trimmed(1.0, 2.0).frames(600, 60.0), 60..120);
        assert_eq!(trimmed(5.0, 99.0).frames(600, 60.0), 300..600);
        assert_eq!(trimmed(50.0, 99.0).frames(600, 60.0), 599..600);
        assert_eq!(trimmed(1.0, 1.001).frames(600, 60.0), 60..61);
    }

    #[test]
    fn saved_edits_come_back_unchanged() {
        let dir = std::env::temp_dir().join(format!("ree-cord-edits-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        assert_eq!(Edits::load(&dir).unwrap(), Edits::default());
        let zoom = |start, target| Segment { start, end: start + 1.5, level: 2.0, target };
        let edits = Edits {
            zooms: Some(vec![
                zoom(0.1, Target::Follow),
                zoom(3.3, Target::Fixed { x: 10.5, y: 20.0 }),
            ]),
            ..trimmed(0.5, 7.25)
        };
        edits.check().unwrap();
        edits.save(&dir).unwrap();
        edits.save(&dir).unwrap(); // replaces the first file
        assert_eq!(Edits::load(&dir).unwrap(), edits);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rejects_nonsense() {
        assert!(trimmed(3.0, 2.0).check().is_err());
        assert!(trimmed(f64::NAN, 2.0).check().is_err());
        let zoom = Segment { start: 2.0, end: 1.0, level: 2.0, target: Target::Follow };
        assert!(Edits { zooms: Some(vec![zoom]), trim: None }.check().is_err());
    }
}
