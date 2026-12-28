//! Measures the auto zoom of recordings, for tuning.
//!
//! `report [--settings file.json] <recording folder>...`

use std::path::Path;

use anyhow::Result;
use ree_cord_core::edits::Edits;
use ree_cord_core::project::Project;
use ree_cord_core::settings::Settings;
use ree_cord_core::{camera, cursor, zoom};

const FPS: u32 = 60;

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1).peekable();
    let mut settings = Settings::default();
    if args.next_if_eq("--settings").is_some() {
        settings =
            serde_json::from_str(&std::fs::read_to_string(args.next().unwrap_or_default())?)?;
    }
    settings.check()?;
    for dir in args {
        report(&dir, &settings)?;
    }
    Ok(())
}

fn report(dir: &str, settings: &Settings) -> Result<()> {
    let (project, events) = Project::load(Path::new(dir))?;
    let edits = Edits::load(Path::new(dir))?;
    let fps = f64::from(FPS);
    let frames = (project.duration * fps).round() as usize;
    let clicks = zoom::clicks(&project, &events);
    let points = cursor::smooth(&events, &clicks, frames, fps, settings.cursor.smoothing);
    let segments = edits
        .zooms
        .map(zoom::tidy)
        .unwrap_or_else(|| zoom::segments(&clicks, project.duration, &settings.zoom));
    let size = (project.width, project.height);
    let views = camera::path(&segments, &clicks, &points, size, FPS, &settings.zoom);

    let (width, height) = (f64::from(size.0), f64::from(size.1));
    let shows = |view: &camera::View, x: f64, y: f64| {
        (view.x - x).abs() <= width / view.zoom / 2.0 + 1.0
            && (view.y - y).abs() <= height / view.zoom / 2.0 + 1.0
    };
    let share = |count: usize| 100.0 * count as f64 / frames.max(1) as f64;
    let zoomed = views.iter().filter(|view| view.zoom > 1.05).count();
    // A cursor on another monitor is meant to be out of view.
    let on_screen = |p: &(f64, f64)| (0.0..width).contains(&p.0) && (0.0..height).contains(&p.1);
    let lost = views
        .iter()
        .zip(&points)
        .filter(|(view, p)| on_screen(p) && !shows(view, p.0, p.1))
        .count();
    let missed = clicks
        .iter()
        .filter(|c| !shows(&views[((c.t * fps) as usize).min(views.len() - 1)], c.x, c.y))
        .count();
    // Camera speed in view widths per second.
    let speed = views
        .windows(2)
        .map(|v| (v[1].x - v[0].x).hypot(v[1].y - v[0].y) * fps * v[1].zoom / width)
        .fold(0.0, f64::max);

    println!("{dir}: {:.1} s, {} clicks, {} zooms", project.duration, clicks.len(), segments.len());
    println!("  zoomed {:.0}% of the time, fastest pan {speed:.1} views/s", share(zoomed));
    println!(
        "  cursor out of view {lost} frames ({:.1}%), clicks out of view {missed}",
        share(lost)
    );
    let lengths: Vec<String> = segments
        .iter()
        .map(|s| {
            let inside = clicks.iter().filter(|c| (s.start..=s.end).contains(&c.t)).count();
            format!("{:.1}-{:.1} ({inside})", s.start, s.end)
        })
        .collect();
    println!("  zooms, start-end (clicks): {}", lengths.join(", "));
    let gaps: Vec<String> =
        segments.windows(2).map(|s| format!("{:.1}", s[1].start - s[0].end)).collect();
    println!("  seconds between zooms: {}", gaps.join(", "));
    Ok(())
}
