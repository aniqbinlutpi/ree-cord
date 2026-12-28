//! Runs `ffmpeg` as a separate process and exchanges raw frames through pipes.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::thread::{self, JoinHandle};

use anyhow::{Context, Result, anyhow, bail};

/// Encoders to try, fastest first, with settings for near-lossless quality.
/// The bundled ffmpeg has no `libx264`, because of its license.
const ENCODERS: &[(&str, &[&str])] = &[
    ("h264_nvenc", &["-preset", "p1", "-rc", "vbr", "-cq", "17", "-b:v", "0"]),
    ("h264_qsv", &["-global_quality", "17"]),
    ("h264_amf", &["-rc", "cqp", "-qp_i", "17", "-qp_p", "17"]),
    ("h264_videotoolbox", &["-q:v", "80"]),
    // Windows' own encoder: with any graphics card, then without one.
    ("h264_mf", &["-hw_encoding", "1", "-rate_control", "u_vbr", "-b:v", "60M"]),
    ("h264_mf", &["-hw_encoding", "0", "-rate_control", "u_vbr", "-b:v", "60M"]),
    ("libx264", &["-preset", "veryfast", "-crf", "17"]),
];

/// The ffmpeg that was installed with the app, or else the one on the PATH.
fn program() -> PathBuf {
    let bundled = std::env::current_exe().ok().and_then(|exe| {
        let name = format!("ffmpeg/ffmpeg{}", std::env::consts::EXE_SUFFIX);
        Some(exe.parent()?.join(name)).filter(|path| path.exists())
    });
    bundled.unwrap_or_else(|| "ffmpeg".into())
}

fn command() -> Command {
    let mut command = Command::new(program());
    command.args(["-hide_banner", "-loglevel", "error", "-nostdin"]);
    #[cfg(windows)]
    {
        // Hides ffmpeg's console window. It also keeps Ctrl+C in our terminal
        // from stopping ffmpeg, which would cut off the end of the video.
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// An encoder's name and settings.
type Choice = (&'static str, &'static [&'static str]);

/// Finds the first encoder that works on this computer at this size.
/// `REE_CORD_ENCODER` can be set to a name from the list, to skip the others.
fn pick_encoder(width: u32, height: u32) -> Result<Choice> {
    let wanted = std::env::var("REE_CORD_ENCODER").ok();
    let source = format!("color=size={width}x{height}:rate=60");
    for (name, settings) in ENCODERS {
        if wanted.as_ref().is_some_and(|wanted| wanted != name) {
            continue;
        }
        let status = command()
            .args(["-f", "lavfi", "-i", &source, "-frames:v", "2", "-c:v", name])
            .args(*settings)
            .args(["-f", "null", "-"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .context("ffmpeg was not found; install it and make sure it is on the PATH")?;
        if status.success() {
            return Ok((name, settings));
        }
    }
    bail!("ffmpeg has no working H.264 encoder for {width}x{height}")
}

/// Collects ffmpeg's error messages without letting the pipe fill up.
fn watch_errors(child: &mut Child) -> JoinHandle<String> {
    let mut stderr = child.stderr.take().expect("stderr is piped");
    thread::spawn(move || {
        let mut text = Vec::new();
        let _ = stderr.read_to_end(&mut text);
        String::from_utf8_lossy(&text).into_owned()
    })
}

fn finish(mut child: Child, errors: JoinHandle<String>) -> Result<()> {
    let status = child.wait()?;
    let errors = errors.join().map_err(|_| anyhow!("the ffmpeg log thread crashed"))?;
    if !status.success() {
        bail!("ffmpeg failed ({status}): {}", errors.trim());
    }
    Ok(())
}

const LABELS: &str = "h264_metadata=colour_primaries=1:transfer_characteristics=1\
    :matrix_coefficients=1:video_full_range_flag=0";

/// How the MP4 file is laid out.
#[derive(Clone, Copy)]
pub enum Layout {
    /// Still playable if writing is interrupted, even by a crash.
    Recording,
    /// Starts playing before it is fully downloaded.
    Sharing,
}

/// Encodes raw frames to an MP4 file.
pub struct Encoder {
    child: Child,
    stdin: ChildStdin,
    errors: JoinHandle<String>,
}

impl Encoder {
    /// `format` is an ffmpeg pixel format such as `bgra`.
    pub fn new(
        path: &std::path::Path,
        size: (u32, u32),
        fps: u32,
        format: &str,
        layout: Layout,
    ) -> Result<Self> {
        let flags = match layout {
            Layout::Recording => "+hybrid_fragmented",
            Layout::Sharing => "+faststart",
        };
        let (encoder, settings) = pick_encoder(size.0, size.1)?;
        let mut child = command()
            .args(["-f", "rawvideo", "-pixel_format", format])
            .args(["-video_size", &format!("{}x{}", size.0, size.1)])
            .args(["-framerate", &fps.to_string(), "-i", "pipe:0"])
            // Convert and label colours explicitly, so every player agrees.
            .args(["-vf", "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p"])
            .args(["-colorspace", "bt709", "-color_primaries", "bt709"])
            .args(["-color_trc", "bt709", "-color_range", "tv"])
            .args(["-c:v", encoder])
            .args(settings)
            // Some encoders leave out the colour labels.
            .args(["-bsf:v", LABELS])
            .args(["-g", &fps.to_string(), "-movflags", flags, "-y"])
            .arg(path)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .context("starting ffmpeg")?;
        let errors = watch_errors(&mut child);
        let stdin = child.stdin.take().expect("stdin is piped");
        Ok(Self { child, stdin, errors })
    }

    pub fn write(&mut self, frame: &[u8]) -> std::io::Result<()> {
        self.stdin.write_all(frame)
    }

    /// Stops at once, leaving an incomplete file.
    pub fn cancel(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    /// Waits until the file is complete. Also explains a failed `write`.
    pub fn finish(self) -> Result<()> {
        drop(self.stdin);
        finish(self.child, self.errors)
    }
}

/// Decodes a recording to raw RGBA frames. Recordings have a constant rate.
pub struct Decoder {
    child: Child,
    stdout: ChildStdout,
    errors: JoinHandle<String>,
}

impl Decoder {
    /// Starts at frame number `first`.
    pub fn new(path: &std::path::Path, fps: u32, first: usize) -> Result<Self> {
        let mut command = command();
        if first > 0 {
            // Aim between two frames, so rounding cannot pick a neighbour.
            let time = (first as f64 - 0.5) / f64::from(fps);
            command.args(["-ss", &format!("{time:.6}")]);
        }
        let mut child = command
            .arg("-i")
            .arg(path)
            .args(["-map", "0:v:0", "-vf", "scale,format=rgba"])
            .args(["-fps_mode", "passthrough"])
            .args(["-f", "rawvideo", "pipe:1"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("starting ffmpeg")?;
        let errors = watch_errors(&mut child);
        let stdout = child.stdout.take().expect("stdout is piped");
        Ok(Self { child, stdout, errors })
    }

    /// Fills `frame` and returns true, or returns false at the end.
    pub fn read(&mut self, frame: &mut [u8]) -> Result<bool> {
        let mut filled = 0;
        while filled < frame.len() {
            match self.stdout.read(&mut frame[filled..])? {
                0 if filled == 0 => return Ok(false),
                0 => bail!("the video ended in the middle of a frame"),
                count => filled += count,
            }
        }
        Ok(true)
    }

    /// Call after `read` returned false, to report decoding errors.
    pub fn finish(self) -> Result<()> {
        drop(self.stdout);
        finish(self.child, self.errors)
    }
}
