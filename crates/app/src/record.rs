//! Recording from the app: hides the window and shows the recording bar.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use ree_cord_capture::Recorder;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, WebviewWindow};
use tauri_plugin_global_shortcut::GlobalShortcutExt;

const SHORTCUT: &str = "Ctrl+Shift+F9";

/// Stops the current recording, if there is one.
#[derive(Default)]
pub struct Stop(Mutex<Option<Sender<()>>>);

impl Stop {
    /// Returns false if nothing is being recorded.
    pub fn now(&self) -> bool {
        self.0.lock().unwrap().as_ref().is_some_and(|stop| stop.send(()).is_ok())
    }
}

#[derive(Serialize)]
pub struct Recorded {
    path: PathBuf,
    ended_early: bool,
    /// Seconds of video lost because this computer was too slow.
    skipped: f64,
}

/// What the bar shows.
#[derive(Clone, Serialize)]
#[serde(tag = "state", rename_all = "lowercase")]
enum Status {
    Starting,
    Recording { seconds: f64, shortcut: Option<&'static str> },
    Saving,
}

/// Records until stopped. Returns when the recording is saved.
pub fn record(app: &AppHandle, folder: &Path) -> Result<Recorded> {
    let stop = app.state::<Stop>();
    let (sender, stopped) = mpsc::channel();
    {
        let mut current = stop.0.lock().unwrap();
        ensure!(current.is_none(), "already recording");
        *current = Some(sender);
    }
    let main = app.get_webview_window("main").context("the main window is gone")?;
    let bar = app.get_webview_window("bar").context("the recording bar is gone")?;

    let result = main
        .hide()
        .and_then(|()| show_bar(&bar))
        .map_err(Into::into)
        .and_then(|()| record_hidden(app, &bar, folder, &stopped));

    *stop.0.lock().unwrap() = None;
    let _ = app.global_shortcut().unregister(SHORTCUT);
    let _ = bar.hide();
    let _ = main.show();
    let _ = main.set_focus();
    result
}

/// Puts the bar at the bottom of the main screen, above the taskbar.
fn show_bar(bar: &WebviewWindow) -> tauri::Result<()> {
    show_status(bar, Status::Starting);
    if let Some(monitor) = bar.primary_monitor()? {
        let (area, size) = (monitor.work_area(), bar.outer_size()?);
        let x = area.position.x + (area.size.width as i32 - size.width as i32) / 2;
        let gap = (24.0 * monitor.scale_factor()) as i32;
        let y = area.position.y + area.size.height as i32 - size.height as i32 - gap;
        bar.set_position(PhysicalPosition::new(x, y))?;
    }
    bar.show()
}

/// Puts the bar above other always-on-top windows, which could otherwise cover
/// the Stop button. Setting the same value twice does nothing, hence the `false`.
fn raise(bar: &WebviewWindow) {
    let _ = bar.set_always_on_top(false);
    let _ = bar.set_always_on_top(true);
}

fn show_status(bar: &WebviewWindow, status: Status) {
    let _ = bar.emit_to("bar", "status", status);
}

fn record_hidden(
    app: &AppHandle,
    bar: &WebviewWindow,
    folder: &Path,
    stopped: &Receiver<()>,
) -> Result<Recorded> {
    // Windows fades the main window out. Wait, so that it is not in the video.
    thread::sleep(Duration::from_millis(300));
    let path = folder.join(chrono::Local::now().format("%Y-%m-%d %H.%M.%S").to_string());
    let recorder = Recorder::start(&path).inspect_err(|_| {
        let _ = fs::remove_dir(&path); // only if it is empty
    })?;
    let started = Instant::now();
    // If another program uses the shortcut, the Stop button still works.
    let registered = app.global_shortcut().on_shortcut(SHORTCUT, |app, _, _| {
        app.state::<Stop>().now();
    });
    let shortcut = registered.is_ok().then_some(SHORTCUT);

    let mut ended_early = false;
    let mut raised = None;
    while !ended_early {
        let seconds = started.elapsed().as_secs_f64();
        if raised != Some(seconds as u64) {
            raised = Some(seconds as u64); // once per second
            raise(bar);
        }
        show_status(bar, Status::Recording { seconds, shortcut });
        match stopped.recv_timeout(Duration::from_millis(200)) {
            Err(RecvTimeoutError::Timeout) => ended_early = recorder.has_failed(),
            _ => break,
        }
    }
    show_status(bar, Status::Saving);
    let (_, skipped) = recorder.stop()?;
    let skipped = f64::from(skipped) / f64::from(ree_cord_render::FPS);
    Ok(Recorded { path, ended_early, skipped })
}
