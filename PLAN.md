# ree-cord: Windows prototype plan

## Goal

Answer one question: **does our auto zoom feel good?**

The prototype is a command-line tool with two commands:

```
ree-cord record --out demo/        # Ctrl+C to stop
ree-cord render demo/ --out demo.mp4
```

Status: milestones 0 to 3 are done; milestone 4 is next.

**In scope:** one full monitor, mouse moves and clicks, auto zoom, smooth cursor, simple background, MP4 export.

**Not in scope yet:** interface, audio, webcam, window or region capture, editing, macOS, Linux.

## How it works

```
record:  screen (cursor hidden) --> screen.mp4 --+
         mouse hook -------------> events.jsonl  +--> project folder
         monitor, clock, settings> project.json -+

render:  events --> zoom segments --> camera path --+
         events --> smoothed cursor path -----------+--> wgpu --> FFmpeg --> MP4
         screen.mp4 --> FFmpeg decode --------------+
```

The raw recording is never changed, so one recording can be rendered many times with different settings.

## Code layout

| Crate | Job | Uses OS APIs? |
|---|---|---|
| `crates/core` | Project format, zoom segments, springs, camera path | No |
| `crates/capture` | Screen and mouse recording; Windows only for now | Yes |
| `crates/render` | `wgpu` scene and FFmpeg input/output | No |
| `crates/ffmpeg` | Runs FFmpeg, picks a working encoder | No |
| `crates/cli` | The `record` and `render` commands | No |

`core` is pure maths, so it can be unit tested without a screen. macOS, Linux and the interface can be added later without changing it.

## Main decisions

| Topic | Decision | Reason |
|---|---|---|
| Capture | `windows-capture` 2.x, encoded by FFmpeg | Its built-in encoder ignores real frame times, so video drifted from the mouse (about 3 frames a minute) |
| FFmpeg | Run `ffmpeg.exe` as a separate process | Avoids linking FFmpeg and installing Clang; can move to `ffmpeg-next` later |
| Mouse | `WH_MOUSE_LL` hook on its own thread | Gets global moves and clicks |
| Clock | Windows performance counter for both video and mouse | Clicks must line up with frames |
| Coordinates | Physical pixels, relative to the recorded monitor | Avoids errors with display scaling and multiple monitors |
| Frame rate | Constant 60 fps; each frame placed by its timestamp and repeated until the next | Windows only sends a frame when the screen changes |
| Cursor | Draw our own arrow at first | Real cursor shapes come later |

## Auto zoom: starting values

These are guesses to tune in milestone 4. They live in `settings.json`, which the first `render` adds to the recording folder.

| Setting | Value |
|---|---|
| Zoom level | 1.8x |
| Start before click | 0.3 s |
| Start panning before a later click | 0.8 s |
| Hold after last click | 1.5 s |
| Merge clicks closer than | 2.5 s |
| Move the camera when the cursor enters | Outer 20% of the view |
| Spring | Critically damped (no bounce) |

Rules:

1. Each click creates a segment. Segments close in time merge into one.
2. If merged clicks are far apart, stay zoomed and pan between them.
3. The camera never shows anything outside the recorded screen.
4. Springs run at a fixed time step, so the same input always gives the same video.

## Milestones

### 0. Setup
- Install Rust (MSVC), Visual Studio Build Tools (C++ compiler and Windows SDK), and FFmpeg.
- Create the Git repository and the four crates.
- **Done when:** `cargo test` and `cargo clippy` pass on the empty project.

### 1. Record
- Capture the primary monitor without the cursor.
- Save mouse events and the time of the first video frame.
- **Done when:** a 60 s recording plays correctly, and clicks on an on-screen flashing test target match the video within 2 frames, at both the start and the end.
- **Result:** no drift (0.02 frames over 60 s). Clicks appear 1.7 frames late, which is Windows' own display delay, plus or minus 0.5; the worst was 2.2. About 2% of frames are repeats. Test again with `scripts/record_test.sh` and `scripts/check_sync.py`.

### 2. Render without zoom
- Decode, draw through `wgpu`, encode. Add the background, rounded corners and cursor.
- **Done when:** the output has the same length as the recording and the cursor sits on the right pixel.

### 3. Auto zoom
- Build zoom segments, the camera path and cursor smoothing in `core`.
- Unit tests: no clicks, one click, a fast burst, distant clicks, a click in a screen corner, a click at the very start or end.
- **Done when:** tests pass and a real recording zooms on every click group.

### 4. Tune and decide
- Record three real demos: a browser, a code editor, and a settings screen with small buttons.
- Look at long pans: the camera leaves before the mouse does, so the cursor is briefly out of view.
- Adjust the values, then compare against Screen Studio samples.
- **Done when:** you would be happy to publish at least two of the three videos without edits.

If milestone 4 fails, fix the zoom before building any interface.

## Risks

| Risk | Plan |
|---|---|
| Clicks and video drift apart | Shared clock; tested in milestone 1 before anything else is built |
| Still screen gives no frames, so the video ends early | Repeat the last frame up to the recorded stop time |
| Clicks are missed when an administrator window is in front | Known Windows limit; document it, or run ree-cord as administrator |
| Text looks blurry when zoomed | Record at full resolution and high bitrate; export at 1080p first |
| Export is slow because frames are copied from GPU to CPU | Accept for the prototype; share GPU textures later |
| Mouse recording raises privacy concerns | Record mouse only, never keys; keep everything on the user's computer |

## Decisions for you

1. **License:** suggested MIT or Apache-2.0. This means not copying code from AGPL projects such as Cap (except its MIT crates) or Recordly.
2. **What makes it different:** suggested "offline, lightweight, best auto zoom". This decides what comes after the prototype.

## After the prototype

1. Tauri interface with preview and editable zooms
2. Microphone, system audio, webcam
3. Window and region capture, real cursor shapes, motion blur
4. macOS
5. Linux: X11 first, then Wayland with reduced click support
