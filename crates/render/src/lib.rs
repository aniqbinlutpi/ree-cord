//! Turns a recording into a finished video.

mod gpu;

use std::path::Path;
use std::sync::mpsc;
use std::thread;

use anyhow::{Context, Result, anyhow, ensure};
use ree_cord_core::camera::{self, View};
use ree_cord_core::project::Project;
use ree_cord_core::settings::Settings;
use ree_cord_core::{cursor, zoom};
use ree_cord_ffmpeg::{Decoder, Encoder, Layout};

use gpu::Gpu;
pub use gpu::Scene;

pub const FPS: u32 = 60;
/// Frames that may wait between two stages.
const QUEUE: usize = 4;

/// Everything needed to draw a recording, calculated once. The export and the
/// live preview both use this, so they cannot disagree.
pub struct Plan {
    pub project: Project,
    /// Width and height of the finished video.
    pub output: (u32, u32),
    /// What to draw in each video frame, at [`FPS`] frames per second.
    pub scenes: Vec<Scene>,
}

impl Plan {
    pub fn new(dir: &Path, settings: &Settings) -> Result<Self> {
        settings.check()?;
        let (project, events) = Project::load(dir)?;
        let frames = ((project.duration * f64::from(FPS)).round() as usize).max(1);
        let clicks = zoom::clicks(&project, &events);
        let cursor =
            cursor::smooth(&events, &clicks, frames, f64::from(FPS), settings.cursor.smoothing);
        ensure!(cursor.len() == frames, "the recording has no mouse events");
        let segments = zoom::segments(&clicks, project.duration, &settings.zoom);
        let size = (project.width, project.height);
        let views = camera::path(&segments, &cursor, size, FPS, &settings.zoom);
        let scenes =
            views.iter().zip(&cursor).map(|(v, c)| scene(&project, settings, *v, *c)).collect();
        Ok(Self { project, output: (settings.frame.width, settings.frame.height), scenes })
    }
}

/// Renders the recording in `dir` to `out`. Calls `progress` with a value
/// from 0 to 1.
pub fn render(
    dir: &Path,
    out: &Path,
    settings: &Settings,
    mut progress: impl FnMut(f64),
) -> Result<()> {
    let Plan { project, output, scenes } = Plan::new(dir, settings)?;
    let video = Project::video_path(dir);
    let same_file =
        out.canonicalize().is_ok_and(|out| video.canonicalize().is_ok_and(|v| v == out));
    ensure!(!same_file, "the output would overwrite the recording");

    let size = (project.width, project.height);
    let gpu = Gpu::new(size, output)?;
    let mut encoder = Encoder::new(out, output, FPS, "rgba", Layout::Sharing)?;
    let frame_bytes = size.0 as usize * size.1 as usize * 4;

    // Decoding, drawing and encoding each get a thread, linked by short
    // queues. Used buffers are sent back so that memory is not reallocated.
    thread::scope(|scope| {
        let (screens, next_screen) = mpsc::sync_channel::<Vec<u8>>(QUEUE);
        let (used_screen, spare_screens) = mpsc::channel::<Vec<u8>>();
        let (images, next_image) = mpsc::sync_channel::<Vec<u8>>(QUEUE);
        let (used_image, spare_images) = mpsc::channel::<Vec<u8>>();

        let decoding = scope.spawn(move || -> Result<()> {
            let mut decoder = Decoder::new(&video, FPS, 0)?;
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
            progress((index + 1) as f64 / scenes.len() as f64);
        }
        drop((next_screen, images));

        let crashed = |_| anyhow!("a video thread crashed");
        decoding.join().map_err(crashed)?.context("reading the recording")?;
        drawing?;
        encoding.join().map_err(crashed)?.with_context(|| format!("writing {}", out.display()))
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
