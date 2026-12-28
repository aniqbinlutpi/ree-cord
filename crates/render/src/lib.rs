//! Turns a recording into a finished video.

mod gpu;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;

use anyhow::{Context, Result, anyhow, ensure};
use ree_cord_core::camera::{self, View};
use ree_cord_core::edits::Edits;
use ree_cord_core::project::{Event, Project};
use ree_cord_core::settings::Settings;
use ree_cord_core::zoom::{Click, Segment};
use ree_cord_core::{cursor, zoom};
use ree_cord_ffmpeg::{Decoder, Encoder, Layout};

use gpu::Gpu;
pub use gpu::Scene;

pub const FPS: u32 = 60;
/// Frames that may wait between two stages.
const QUEUE: usize = 4;

/// A recording, read from its folder once.
pub struct Recording {
    pub dir: PathBuf,
    pub project: Project,
    pub events: Vec<Event>,
    pub clicks: Vec<Click>,
}

impl Recording {
    pub fn load(dir: &Path) -> Result<Self> {
        let (project, events) = Project::load(dir)?;
        ensure!(!events.is_empty(), "the recording has no mouse events");
        let clicks = zoom::clicks(&project, &events);
        Ok(Self { dir: dir.to_owned(), project, events, clicks })
    }

    pub fn frames(&self) -> usize {
        ((self.project.duration * f64::from(FPS)).round() as usize).max(1)
    }

    pub fn automatic_zooms(&self, settings: &Settings) -> Vec<Segment> {
        zoom::segments(&self.clicks, self.project.duration, &settings.zoom)
    }

    /// What to draw in each video frame, at [`FPS`] frames per second. The
    /// export and the live preview both use this, so they cannot disagree.
    pub fn scenes(&self, settings: &Settings, edits: &Edits) -> Result<Vec<Scene>> {
        settings.check()?;
        edits.check()?;
        let fps = f64::from(FPS);
        let smoothing = settings.cursor.smoothing;
        let cursor = cursor::smooth(&self.events, &self.clicks, self.frames(), fps, smoothing);
        let segments = match &edits.zooms {
            Some(zooms) => zoom::tidy(zooms.clone()),
            None => self.automatic_zooms(settings),
        };
        let size = (self.project.width, self.project.height);
        let views = camera::path(&segments, &self.clicks, &cursor, size, FPS, &settings.zoom);
        let scenes = views.iter().zip(&cursor);
        Ok(scenes.map(|(view, at)| scene(&self.project, settings, *view, *at)).collect())
    }
}

/// Renders a recording to `out`. `progress` gets a value from 0 to 1 and
/// returns whether to continue. Returns false if it was cancelled.
///
/// The video is first written next to `out` under a temporary name, so an
/// existing file is replaced only by a complete one.
pub fn render(
    recording: &Recording,
    settings: &Settings,
    edits: &Edits,
    out: &Path,
    progress: impl FnMut(f64) -> bool,
) -> Result<bool> {
    let video = Project::video_path(&recording.dir);
    let same_file =
        out.canonicalize().is_ok_and(|out| video.canonicalize().is_ok_and(|v| v == out));
    ensure!(!same_file, "the output would overwrite the recording");

    if out.exists() {
        // Find out now, not after rendering, that it cannot be replaced.
        let open = fs::OpenOptions::new().write(true).open(out);
        open.with_context(|| format!("replacing {}", out.display()))?;
    }

    let temporary = out.with_extension("unfinished.mp4");
    let result = render_to(recording, settings, edits, &temporary, progress).and_then(|finished| {
        if finished {
            fs::rename(&temporary, out).with_context(|| format!("replacing {}", out.display()))?;
        }
        Ok(finished)
    });
    if !matches!(result, Ok(true)) {
        let _ = fs::remove_file(&temporary);
    }
    result
}

fn render_to(
    recording: &Recording,
    settings: &Settings,
    edits: &Edits,
    out: &Path,
    mut progress: impl FnMut(f64) -> bool,
) -> Result<bool> {
    let all_scenes = recording.scenes(settings, edits)?;
    let range = edits.frames(all_scenes.len(), f64::from(FPS));
    let first = range.start;
    let scenes = &all_scenes[range];
    let video = Project::video_path(&recording.dir);
    let size = (recording.project.width, recording.project.height);
    let output = (settings.frame.width, settings.frame.height);
    let gpu = Gpu::new(size, output)?;
    let mut encoder = Encoder::new(out, output, FPS, "rgba", Layout::Sharing)?;
    let frame_bytes = size.0 as usize * size.1 as usize * 4;
    let cancelled = AtomicBool::new(false);
    let cancelled = &cancelled;

    // Decoding, drawing and encoding each get a thread, linked by short
    // queues. Used buffers are sent back so that memory is not reallocated.
    thread::scope(|scope| {
        let (screens, next_screen) = mpsc::sync_channel::<Vec<u8>>(QUEUE);
        let (used_screen, spare_screens) = mpsc::channel::<Vec<u8>>();
        let (images, next_image) = mpsc::sync_channel::<Vec<u8>>(QUEUE);
        let (used_image, spare_images) = mpsc::channel::<Vec<u8>>();

        let decoding = scope.spawn(move || -> Result<()> {
            let mut decoder = Decoder::new(&video, FPS, first)?;
            loop {
                let mut screen = spare_screens.try_recv().unwrap_or_default();
                screen.resize(frame_bytes, 0);
                if !decoder.read(&mut screen)? {
                    return decoder.finish();
                }
                if screens.send(screen).is_err() {
                    return Ok(()); // enough frames have been drawn
                }
            }
        });
        let encoding = scope.spawn(move || -> Result<()> {
            for image in next_image {
                if encoder.write(&image).is_err() {
                    break; // `finish` reports what went wrong
                }
                let _ = used_image.send(image);
            }
            if cancelled.load(Ordering::Relaxed) {
                encoder.cancel();
                return Ok(());
            }
            encoder.finish()
        });

        let mut drawing = Ok(());
        for (index, scene) in scenes.iter().enumerate() {
            // If the video is a little short, its last frame stays visible.
            if let Ok(screen) = next_screen.recv() {
                gpu.set_screen(&screen);
                let _ = used_screen.send(screen);
            } else if index == 0 {
                drawing = Err(anyhow!("the recording has no video frames"));
                break;
            }
            let mut image = spare_images.try_recv().unwrap_or_default();
            drawing = gpu.draw(scene, &mut image);
            if drawing.is_err() || images.send(image).is_err() {
                break;
            }
            if !progress((index + 1) as f64 / scenes.len() as f64) {
                cancelled.store(true, Ordering::Relaxed);
                break;
            }
        }
        drop((next_screen, images));

        let crashed = |_| anyhow!("a video thread crashed");
        decoding.join().map_err(crashed)?.context("reading the recording")?;
        drawing?;
        encoding.join().map_err(crashed)?.with_context(|| format!("writing {}", out.display()))?;
        Ok(!cancelled.load(Ordering::Relaxed))
    })
}

fn scene(project: &Project, settings: &Settings, view: View, cursor: (f64, f64)) -> Scene {
    let (width, height) = (f64::from(project.width), f64::from(project.height));
    let frame = &settings.frame;
    let (out_w, out_h) = (f64::from(frame.width), f64::from(frame.height));

    // The largest rectangle with the shape of the screen, on whole pixels.
    let padding = frame.padding * out_h;
    let fit = ((out_w - 2.0 * padding) / width).min((out_h - 2.0 * padding) / height);
    let (w, h) = ((width * fit).round(), (height * fit).round());
    let (x, y) = (((out_w - w) / 2.0).round(), ((out_h - h) / 2.0).round());

    let (visible_w, visible_h) = (width / view.zoom, height / view.zoom);
    let (left, top) = (view.x - visible_w / 2.0, view.y - visible_h / 2.0);
    let scale = w / visible_w;
    // Pixel centres are at .5, so a click on pixel 10 is drawn at 10.5.
    let cursor_x = x + (cursor.0 + 0.5 - left) * w / visible_w;
    let cursor_y = y + (cursor.1 + 0.5 - top) * h / visible_h;

    let color = |c: [u8; 3]| [c[0], c[1], c[2], 255].map(|v| f32::from(v) / 255.0);
    let pack = |v: [f64; 4]| v.map(|v| v as f32);
    Scene {
        frame: pack([x, y, w, h]),
        view: pack([left / width, top / height, visible_w / width, visible_h / height]),
        cursor: pack([cursor_x, cursor_y, scale * project.scale * settings.cursor.size, 1.0]),
        background_from: color(frame.background[0]),
        background_to: color(frame.background[1]),
        output: pack([out_w, out_h, frame.radius * out_h, 1.0 / scale]),
    }
}
