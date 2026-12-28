# ree-cord

**A screen recorder for Windows that zooms in on your clicks by itself.**

Record your screen, run one command, and get a polished demo video with smooth zooms, a clean cursor and a nice background. No video editing needed.

![A sample app recorded with ree-cord: the camera zooms in on each click and follows the cursor](docs/images/demo.gif)

> **Status: early prototype.** It works from the command line, on Windows only. A desktop app is in progress; so far it can only preview a recording.

## What is this?

In a normal screen recording, small buttons and text are hard to see, and adding zooms by hand in a video editor takes a long time.

ree-cord saves your mouse movements and clicks along with the screen. It then uses them to decide where the camera should look: it zooms in when you click, follows the cursor while you work, and zooms out when you are done.

It suits product demos, tutorials, bug reports and short clips for social media.

| Raw recording | After ree-cord |
|:---:|:---:|
| The whole screen, all the time | Zoomed in on the action, with a background |

![The same moment before and after: the raw screen on the left, the zoomed result on the right](docs/images/before-after.png)

<sub>These images use a made-up sample app, rendered by ree-cord.</sub>

## Features

- **Automatic zoom** on clicks. Clicks close together share one zoom, and the camera pans between them.
- **Smooth camera** that never bounces and never shows anything outside your screen.
- **Smooth, larger cursor**, drawn again in the final video so it stays sharp when zoomed.
- **Background, padding and rounded corners.**
- **60 fps MP4 export**, using your graphics card to encode when possible.
- **Change your mind later:** the raw recording is never modified, so you can render it again with other settings.
- **Private:** everything stays on your computer. It records the mouse, never the keyboard.

## Getting started

### You need

- Windows (developed and tested on Windows 11)
- [Rust](https://rustup.rs), a recent stable version, with the Visual Studio C++ Build Tools
- [FFmpeg](https://ffmpeg.org/download.html), version 8 or newer, available on your `PATH`

### Build

```powershell
git clone https://github.com/aniqbinlutpi/ree-cord.git
cd ree-cord
cargo build --release -p ree-cord
```

The program is then at `target\release\ree-cord.exe`.

### Record

```powershell
.\target\release\ree-cord.exe record --out my-recording
```

This records your main monitor. Press **Ctrl+C** in the terminal to stop, or add `--seconds 30` to stop automatically.

### Render

```powershell
.\target\release\ree-cord.exe render my-recording --out my-video.mp4
```

If `my-video.mp4` already exists, it is replaced.

| Option | What it does |
|---|---|
| `--no-zoom` | Keeps the background and cursor, but does not zoom |
| `--settings <file>` | Uses another settings file |

### Desktop app (early)

The app can record, change zooms on a timeline, trim, change the look and export. Building it also needs [Node.js](https://nodejs.org).

```powershell
npm --prefix crates/app/ui install
npm --prefix crates/app/ui run build
cargo run --release -p ree-cord-app
```

Press **Ctrl+Shift+F9** or the Stop button to finish a recording. Recordings are saved in `Videos\ree-cord`.

To make an installer that includes FFmpeg (also needs [Python](https://www.python.org)):

```powershell
python scripts/get_ffmpeg.py
python scripts/collect_licenses.py
cd crates/app
npx --prefix ui tauri build --config tauri.installer.json
```

It is saved in `target\release\bundle\nsis`.

## Changing the look

The first render adds a `settings.json` file, with all the default values, to your recording folder. Edit it and render again.

| Setting | Meaning |
|---|---|
| `zoom.level` | How far to zoom in; `2.0` is twice as large |
| `zoom.lead` | Seconds before a click at which zooming in starts |
| `zoom.hold` | Seconds to stay zoomed in after the last click |
| `zoom.merge` | Clicks closer together than this many seconds share one zoom |
| `zoom.zoom_speed`, `zoom.pan_speed` | How quickly the camera zooms and moves |
| `cursor.size` | Cursor size; `1.0` is the normal Windows size |
| `cursor.smoothing` | How much to smooth the cursor; `0` keeps the raw movement |
| `frame.width`, `frame.height` | Size of the finished video in pixels |
| `frame.padding`, `frame.radius` | Space around the screen and corner rounding, as a fraction of the video height |
| `frame.background` | The two gradient colours, as red, green and blue from 0 to 255 |

## How it works

```mermaid
flowchart LR
    S[Screen] --> V[screen.mp4]
    M[Mouse] --> E[events.jsonl]
    E --> Z[Zoom and camera path]
    E --> C[Smooth cursor]
    V --> G[Draw each frame on the GPU]
    Z --> G
    C --> G
    G --> O[Finished MP4]
```

| Folder | What it does |
|---|---|
| `crates/core` | Works out the zooms, camera path and cursor path |
| `crates/capture` | Records the screen and mouse on Windows |
| `crates/render` | Draws the finished frames with `wgpu` |
| `crates/ffmpeg` | Reads and writes video through FFmpeg |
| `crates/cli` | The `ree-cord` command |
| `crates/app` | The desktop app, built with Tauri and Svelte |

To run the tests:

```powershell
cargo test --workspace --exclude ree-cord-app
```

## Current limits

- Records the main monitor only, not a single window or area
- No sound or webcam yet
- The cursor is always drawn as an arrow
- Clicks are missed while a window running as administrator is in front, unless ree-cord also runs as administrator

## Roadmap

1. Desktop app: more graphics cards and displays, signed installer (recording, editing and export work)
2. Microphone, system sound and webcam
3. Window and area recording, real cursor shapes, motion blur
4. macOS, then Linux

## Contributing

Bug reports, ideas and code are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md) to get started.

## License

ree-cord is open source under the [MIT License](LICENSE). You are free to use, change and share it.
