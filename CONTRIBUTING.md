# Contributing to ree-cord

Thanks for helping! Bug reports, ideas, documentation fixes and code are all welcome.

## Report a bug or suggest an idea

Open an [issue](https://github.com/aniqbinlutpi/ree-cord/issues). For a bug, please include:

- what you did, what you expected, and what happened instead
- your Windows version, graphics card, screen resolution and display scaling
- the full error message, if there is one

**Do not attach a recording that shows anything private.** The recording folder contains everything that was on your screen.

For a large change, please open an issue first, so we can agree on the approach before you spend time on it.

## Set up

Follow [Getting started](README.md#getting-started) in the README. You need Windows, Rust with the Visual Studio C++ Build Tools, and FFmpeg on your `PATH`. The desktop app also needs Node.js.

The [table of folders](README.md#how-it-works) shows where everything is. `crates/core` is the easiest place to start: it is pure maths, so it can be tested without a screen or graphics card.

## Before you send a change

Format the code and run the checks:

```powershell
cargo fmt --all
cargo clippy --workspace --exclude ree-cord-app --all-targets
cargo test --workspace --exclude ree-cord-app
```

If you changed the desktop app, build its interface before checking the Rust side:

```powershell
npm --prefix crates/app/ui install
npm --prefix crates/app/ui run build
cargo clippy -p ree-cord-app --all-targets
```

Some things can only be checked on a real screen. These tests need [Python](https://www.python.org):

| If you changed | Run | What it does |
|---|---|---|
| Recording | `sh scripts/record_test.sh test-recording 60`, then `python scripts/check_sync.py test-recording` | Checks that clicks and video line up. It covers the screen and moves the mouse for about a minute. Shorter recordings can fail on drift by chance. |
| App: recording | `node scripts/test_recording.mjs` | Covers the screen and uses the real mouse and keyboard. |
| App: editor | `node scripts/test_editor.mjs <recording folder>` | Checks every edit, undo, saving, and that the preview matches the export. |
| App: export | `node scripts/test_export.mjs <recording folder>` | Checks the look settings, export, cancelling and errors. |
| Installer | `powershell -File scripts/test_installer.ps1` | Installs the app, records with it, and uninstalls it. |

Do not use the computer while a test that covers the screen or drives the app is running. To test with another encoder, set `REE_CORD_ENCODER`, for example to `h264_mf`.

The app tests need a special build: `cargo build --release -p ree-cord-app --features test-driver`. Never share that build.

`record_test.sh` needs a Unix-style shell, such as Git Bash.

## Send a change

1. Fork the repository and create a branch.
2. Keep each pull request to one topic, and add a test when you change how `crates/core` behaves.
3. Open a pull request that says what changed, why, and how you tested it. For visual changes, add a short clip or a before and after picture.

## Rules to keep

- **The raw recording is never changed**, so it can always be rendered again.
- **Privacy:** record the mouse, never the keyboard, and never upload anything.
- **The same input always gives the same video.** The camera moves in fixed time steps.
- **The preview and the export share the same calculations and shader**, so they always match.
- **Only `crates/capture` records the screen and mouse.** Keep operating system code out of `crates/core`, so other systems can be added later.
- Do not copy code from projects with a license that does not fit MIT, such as the GPL or AGPL.

By contributing, you agree that your work is shared under the [MIT License](LICENSE).
