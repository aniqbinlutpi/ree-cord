mod clock;
mod mouse;
mod screen;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use ree_cord_core::project::{Event, Project};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, HMONITOR, MONITORINFO};
use windows::Win32::System::Console::SetConsoleCtrlHandler;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, MDT_EFFECTIVE_DPI,
    SetProcessDpiAwarenessContext,
};
use windows_capture::monitor::Monitor;

use mouse::MouseLog;
use screen::ScreenCapture;

/// Makes Windows report physical pixels. Call once, before anything else.
pub fn enable_dpi_awareness() {
    // Fails only if the awareness was already set, which is fine.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

/// Makes sure Ctrl+C can stop a recording. Some launchers start programs with
/// Ctrl+C ignored, and the recording would then be impossible to stop normally.
pub fn allow_ctrl_c() {
    // Fails only without a console, and then there is no Ctrl+C either.
    let _ = unsafe { SetConsoleCtrlHandler(None, false) };
}

/// Records the primary monitor and the mouse until [`Recorder::stop`].
pub struct Recorder {
    dir: PathBuf,
    screen: ScreenCapture,
    mouse: MouseLog,
    size: (u32, u32),
    origin: (i32, i32),
    scale: f64,
}

impl Recorder {
    pub fn start(dir: &Path) -> Result<Self> {
        ensure!(
            !dir.join("project.json").exists() && !Project::video_path(dir).exists(),
            "{} already contains a recording",
            dir.display()
        );
        fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;

        let monitor = Monitor::primary().context("finding the primary monitor")?;
        let handle = HMONITOR(monitor.as_raw_hmonitor());
        let mut info =
            MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        unsafe { GetMonitorInfoW(handle, &mut info) }.ok().context("reading monitor position")?;
        let rect = info.rcMonitor;
        let size = ((rect.right - rect.left) as u32, (rect.bottom - rect.top) as u32);
        ensure!(size.0 % 2 == 0 && size.1 % 2 == 0, "monitor size {size:?} must be even");
        let (mut dpi, mut dpi_y) = (96, 96);
        unsafe { GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y) }?;

        // The mouse starts first so that no click after the first frame is lost.
        let mouse = MouseLog::start()?;
        let screen = ScreenCapture::start(monitor, size, &Project::video_path(dir))?;
        Ok(Self {
            dir: dir.to_owned(),
            screen,
            mouse,
            size,
            origin: (rect.left, rect.top),
            scale: f64::from(dpi) / 96.0,
        })
    }

    /// True if capture ended by itself, for example after a display change.
    pub fn has_failed(&self) -> bool {
        self.screen.is_finished()
    }

    /// Saves the recording. Also returns how many frames were skipped because
    /// this computer was too slow.
    pub fn stop(self) -> Result<(Project, u32)> {
        let stopped = clock::now();
        let raw = self.mouse.stop()?;
        let (started, skipped) = self.screen.stop(stopped)?;

        let seconds = |t: i64| clock::seconds(t - started);
        let mut events: Vec<Event> = Vec::with_capacity(raw.len());
        for event in raw {
            let event = Event {
                t: seconds(event.time),
                kind: event.kind,
                x: f64::from(event.x - self.origin.0),
                y: f64::from(event.y - self.origin.1),
            };
            if event.t >= 0.0 {
                events.push(event);
            } else {
                // Keep only the last position from before the first frame.
                events.clear();
                events.push(Event {
                    t: 0.0,
                    kind: ree_cord_core::project::EventKind::Move,
                    ..event
                });
            }
        }

        let duration = seconds(stopped).max(Duration::from_millis(1).as_secs_f64());
        let project = Project::new(self.size.0, self.size.1, self.scale, duration);
        project.save(&self.dir, &events)?;
        Ok((project, skipped))
    }
}
