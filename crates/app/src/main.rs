//! `ree-cord-app [recording to open] [--recordings <folder>]`

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod problem;
mod record;
mod video;

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use anyhow::{Context, Result, anyhow, ensure};
use ree_cord_core::edits::Edits;
use ree_cord_core::project::Project;
use ree_cord_core::settings::Settings;
use ree_cord_core::zoom::Segment;
use ree_cord_render::{FPS, Recording};
use serde::Serialize;
use tauri::ipc::{Channel, Response};
use tauri::{AppHandle, Manager, State, WebviewWindow, Window, WindowEvent};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};

use problem::explain;
use record::{Recorded, Stop};

struct App {
    /// Where recordings are saved, if not in the usual place.
    folder: Option<PathBuf>,
    /// Recording to open at the start.
    first: Option<PathBuf>,
    open: Mutex<Option<Arc<Recording>>>,
    /// Set to true to cancel the running export.
    export: Mutex<Option<Arc<AtomicBool>>>,
}

impl App {
    fn recording(&self) -> Result<Arc<Recording>> {
        self.open.lock().unwrap().clone().context("no recording is open")
    }
}

/// Where recordings are saved.
fn folder(app: &AppHandle) -> Result<PathBuf> {
    match &app.state::<App>().folder {
        Some(folder) => Ok(folder.clone()),
        None => Ok(app.path().video_dir()?.join("ree-cord")),
    }
}

type Reply<T> = std::result::Result<T, String>;

fn reply<T>(result: Result<T>) -> Reply<T> {
    result.map_err(|error| explain(&error))
}

/// Runs long work outside the threads that answer the interface.
async fn in_background<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Reply<T> {
    let result = tauri::async_runtime::spawn_blocking(work).await;
    reply(result.unwrap_or_else(|_| Err(anyhow!("ree-cord ran into an internal error"))))
}

#[tauri::command]
fn first_recording(app: State<App>) -> Option<PathBuf> {
    app.first.clone()
}

#[derive(Serialize)]
struct Listed {
    name: String,
    path: PathBuf,
    /// Seconds; `None` if the recording was interrupted.
    duration: Option<f64>,
}

/// All recordings, newest first.
#[tauri::command(async)]
fn recordings(app: AppHandle) -> Reply<Vec<Listed>> {
    let list = || -> Result<Vec<Listed>> {
        let folder = folder(&app)?;
        let mut found = Vec::new();
        if !folder.exists() {
            return Ok(found);
        }
        for entry in fs::read_dir(&folder)? {
            let path = entry?.path();
            if !Project::video_path(&path).exists() {
                continue;
            }
            let project = fs::read_to_string(path.join("project.json")).ok();
            let project = project.and_then(|text| serde_json::from_str::<Project>(&text).ok());
            found.push(Listed {
                name: path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                path,
                duration: project.map(|project| project.duration),
            });
        }
        // The names start with the date.
        found.sort_by(|a, b| b.name.cmp(&a.name));
        Ok(found)
    };
    reply(list().context("reading the list of recordings"))
}

#[tauri::command]
async fn record(app: AppHandle) -> Reply<Recorded> {
    in_background(move || record::record(&app, &folder(&app)?)).await
}

#[tauri::command]
fn stop_recording(stop: State<Stop>) {
    stop.now();
}

#[derive(Serialize)]
struct Opened {
    name: String,
    screen: (u32, u32),
    fps: u32,
    duration: f64,
    /// Times of the clicks, in seconds.
    clicks: Vec<f64>,
    settings: Settings,
    edits: Edits,
}

#[tauri::command(async)]
fn open(app: State<App>, path: PathBuf) -> Reply<Opened> {
    let open = || -> Result<Opened> {
        let recording = Recording::load(&path)?;
        let opened = Opened {
            name: path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            screen: (recording.project.width, recording.project.height),
            fps: FPS,
            duration: recording.project.duration,
            clicks: recording.clicks.iter().map(|click| click.t).collect(),
            settings: Settings::of_recording(&path)?,
            edits: Edits::load(&path)?,
        };
        *app.open.lock().unwrap() = Some(Arc::new(recording));
        Ok(opened)
    };
    reply(open())
}

/// The shader input for the frames `from..to`, back to back, as raw bytes.
/// Sending all frames of a long recording takes too long during a drag.
#[tauri::command(async)]
fn scenes(
    app: State<App>,
    settings: Settings,
    edits: Edits,
    from: usize,
    to: usize,
) -> Reply<Response> {
    let scenes = app.recording().and_then(|recording| recording.scenes(&settings, &edits));
    reply(scenes.map(|scenes| {
        let to = to.min(scenes.len());
        Response::new(bytemuck::cast_slice(&scenes[from.min(to)..to]).to_vec())
    }))
}

#[tauri::command(async)]
fn automatic_zooms(app: State<App>, settings: Settings) -> Reply<Vec<Segment>> {
    reply(app.recording().map(|recording| recording.automatic_zooms(&settings)))
}

#[tauri::command(async)]
fn save(app: State<App>, settings: Settings, edits: Edits) -> Reply<()> {
    let save = || {
        let recording = app.recording()?;
        settings.check()?;
        edits.check()?;
        settings.save(&recording.dir)?;
        edits.save(&recording.dir)
    };
    reply(save())
}

/// Asks where to save the video. Returns `None` if the user cancels.
#[tauri::command]
async fn choose_output(window: WebviewWindow, name: String) -> Reply<Option<PathBuf>> {
    in_background(move || {
        let dialog = window.dialog().file().set_parent(&window);
        let chosen = dialog
            .set_title("Export video")
            .set_file_name(format!("{name}.mp4"))
            .add_filter("MP4 video", &["mp4"])
            .blocking_save_file();
        Ok(chosen.map(|path| path.into_path()).transpose()?)
    })
    .await
}

/// Returns false if the export was cancelled.
#[tauri::command]
async fn export(
    app: AppHandle,
    out: PathBuf,
    settings: Settings,
    edits: Edits,
    progress: Channel<f64>,
) -> Reply<bool> {
    in_background(move || {
        let state = app.state::<App>();
        let recording = state.recording()?;
        let is_mp4 = out.extension().is_some_and(|end| end.eq_ignore_ascii_case("mp4"));
        ensure!(is_mp4, "The file name must end in .mp4.");
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut current = state.export.lock().unwrap();
            ensure!(current.is_none(), "another export is still running");
            *current = Some(cancel.clone());
        }
        let mut shown = 0.0;
        let result = ree_cord_render::render(&recording, &settings, &edits, &out, |done| {
            if done - shown >= 0.005 || done >= 1.0 {
                shown = done;
                let _ = progress.send(done);
            }
            !cancel.load(Ordering::Relaxed)
        });
        *state.export.lock().unwrap() = None;
        result
    })
    .await
}

#[tauri::command]
fn cancel_export(app: State<App>) {
    if let Some(cancel) = &*app.export.lock().unwrap() {
        cancel.store(true, Ordering::Relaxed);
    }
}

#[tauri::command(async)]
fn show_in_folder(path: PathBuf) -> Reply<()> {
    reply(tauri_plugin_opener::reveal_item_in_dir(path).map_err(Into::into))
}

/// Closing the main window ends the app, after asking if an export is running.
fn on_close(window: &Window) {
    let app = window.app_handle();
    if app.state::<App>().export.lock().unwrap().is_none() {
        app.exit(0);
        return;
    }
    let handle = app.clone();
    let buttons = MessageDialogButtons::OkCancelCustom("Stop and close".into(), "Continue".into());
    app.dialog()
        .message("The video is not finished. Stop the export and close ree-cord?")
        .parent(window)
        .title("Export is running")
        .buttons(buttons)
        .show(move |close| {
            if !close {
                return;
            }
            cancel_export(handle.state());
            // The unfinished file is removed before the app ends.
            while handle.state::<App>().export.lock().unwrap().is_some() {
                thread::sleep(std::time::Duration::from_millis(50));
            }
            handle.exit(0);
        });
}

fn arguments() -> App {
    let (mut folder, mut first) = (None, None);
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--recordings" {
            folder = args.next().map(PathBuf::from);
        } else {
            first = Some(arg.into());
        }
    }
    App { folder, first, open: Mutex::default(), export: Mutex::default() }
}

fn main() -> Result<()> {
    #[allow(unused_mut)]
    let mut context = tauri::generate_context!();
    #[cfg(feature = "test-driver")]
    if let Ok(port) = std::env::var("REE_CORD_TEST_PORT") {
        for window in &mut context.config_mut().app.windows {
            window.additional_browser_args = Some(format!("--remote-debugging-port={port}"));
        }
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(Stop::default())
        .manage(arguments())
        .register_asynchronous_uri_scheme_protocol("recording", |context, request, responder| {
            // Only ever the open recording, whatever address was asked for.
            let open = context.app_handle().state::<App>().recording().ok();
            thread::spawn(move || {
                let path = open.map(|recording| Project::video_path(&recording.dir));
                responder.respond(video::respond(path.as_deref(), &request));
            });
        })
        .invoke_handler(tauri::generate_handler![
            first_recording,
            recordings,
            record,
            stop_recording,
            open,
            scenes,
            automatic_zooms,
            save,
            choose_output,
            export,
            cancel_export,
            show_in_folder,
        ])
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                if window.label() == "main" {
                    on_close(window);
                } else {
                    window.state::<Stop>().now(); // closing the bar stops recording
                }
            }
        })
        .run(context)?;
    Ok(())
}
