//! `ree-cord-app <recording folder> [--test <folder for results>]`

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod video;

use std::path::PathBuf;
use std::thread;

use anyhow::{Context, Result};
use ree_cord_core::project::Project;
use ree_cord_core::settings::Settings;
use ree_cord_render::{FPS, Plan};
use serde::Serialize;
use tauri::ipc::{InvokeBody, Request, Response};
use tauri::{AppHandle, Manager, State};

struct Open {
    dir: Option<PathBuf>,
    /// Where the self-test saves its results; `None` in normal use.
    test: Option<PathBuf>,
}

#[derive(Serialize)]
struct Info {
    screen: (u32, u32),
    output: (u32, u32),
    fps: u32,
    test: bool,
}

fn plan(open: &Open) -> Result<Plan> {
    let dir = open.dir.as_ref().context("no recording is open")?;
    let path = dir.join("settings.json");
    let settings = if path.exists() { Settings::load(&path)? } else { Settings::default() };
    Plan::new(dir, &settings)
}

fn text(error: impl Into<anyhow::Error>) -> String {
    format!("{:#}", error.into())
}

#[tauri::command(async)]
fn info(open: State<Open>) -> Result<Info, String> {
    let plan = plan(&open).map_err(text)?;
    let screen = (plan.project.width, plan.project.height);
    Ok(Info { screen, output: plan.output, fps: FPS, test: open.test.is_some() })
}

/// The shader input for every frame, back to back, as raw bytes.
#[tauri::command(async)]
fn scenes(open: State<Open>) -> Result<Response, String> {
    let plan = plan(&open).map_err(text)?;
    Ok(Response::new(bytemuck::cast_slice(&plan.scenes).to_vec()))
}

/// Saves a self-test result. The file name is in the `name` header.
#[tauri::command(async)]
fn save_test(open: State<Open>, request: Request) -> Result<(), String> {
    let dir = open.test.as_ref().ok_or("not a test")?;
    let name = request.headers().get("name").and_then(|name| name.to_str().ok());
    let name = name.filter(|name| !name.contains(['/', '\\', ':'])).ok_or("bad name")?;
    let InvokeBody::Raw(bytes) = request.body() else { return Err("expected bytes".into()) };
    std::fs::create_dir_all(dir).and_then(|()| std::fs::write(dir.join(name), bytes)).map_err(text)
}

#[tauri::command]
fn finish_test(app: AppHandle, open: State<Open>) {
    if open.test.is_some() {
        app.exit(0);
    }
}

fn main() -> Result<()> {
    let mut open = Open { dir: None, test: None };
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--test" {
            open.test = args.next().map(PathBuf::from);
        } else {
            open.dir = Some(arg.into());
        }
    }

    tauri::Builder::default()
        .manage(open)
        .register_asynchronous_uri_scheme_protocol("recording", |context, request, responder| {
            // Only ever the open recording, whatever address was asked for.
            let open = context.app_handle().state::<Open>();
            let path = open.dir.as_deref().map(Project::video_path);
            thread::spawn(move || responder.respond(video::respond(path.as_deref(), &request)));
        })
        .invoke_handler(tauri::generate_handler![info, scenes, save_test, finish_test])
        .run(tauri::generate_context!())?;
    Ok(())
}
