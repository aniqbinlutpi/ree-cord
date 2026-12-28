//! Monitor capture into an MP4, without the cursor.
//!
//! Windows sends a frame only when the screen changes, stamped with the time
//! it was shown. The video has a constant frame rate, so each frame is placed
//! by its timestamp and repeated until the next one. That keeps the video in
//! step with the mouse events however long the recording is.

use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use ree_cord_ffmpeg::{Encoder, Layout};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CPU_ACCESS_READ, D3D11_MAP_FLAG_DO_NOT_WAIT, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING, ID3D11DeviceContext, ID3D11Multithread,
    ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::DXGI_ERROR_WAS_STILL_DRAWING;
use windows::core::Interface;
use windows_capture::capture::{
    CaptureControl, Context as CaptureContext, GraphicsCaptureApiHandler,
};
use windows_capture::frame::Frame;
use windows_capture::graphics_capture_api::InternalCaptureControl;
use windows_capture::monitor::Monitor;
use windows_capture::settings::{
    ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings,
    MinimumUpdateIntervalSettings, SecondaryWindowSettings, Settings,
};

use super::clock;

const FPS: u32 = 60;
/// Frames that may wait for the encoder, held in graphics memory.
const QUEUE: usize = 12;

type BoxError = Box<dyn std::error::Error + Send + Sync>;

enum Message {
    Frame { time: i64, texture: ID3D11Texture2D, context: ID3D11DeviceContext },
    Stop { time: i64 },
}

struct Flags {
    frames: Sender<Message>,
    /// Textures the writer has finished with.
    recycled: Receiver<ID3D11Texture2D>,
    size: (u32, u32),
}

struct Handler {
    flags: Flags,
    textures_made: usize,
    skipped: u32,
}

impl Handler {
    /// A CPU-readable texture, or `None` if the encoder is too far behind.
    fn free_texture(&mut self, frame: &Frame) -> windows::core::Result<Option<ID3D11Texture2D>> {
        if let Ok(texture) = self.flags.recycled.try_recv() {
            return Ok(Some(texture));
        }
        if self.textures_made == QUEUE {
            return Ok(None);
        }
        self.textures_made += 1;
        let description = D3D11_TEXTURE2D_DESC {
            Width: frame.width(),
            Height: frame.height(),
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_STAGING,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..Default::default()
        };
        let mut texture = None;
        unsafe { frame.device().CreateTexture2D(&description, None, Some(&mut texture)) }?;
        Ok(texture)
    }
}

impl GraphicsCaptureApiHandler for Handler {
    type Flags = Flags;
    type Error = BoxError;

    fn new(context: CaptureContext<Flags>) -> Result<Self, BoxError> {
        // The writer thread uses the same context to read the pixels.
        let shared: ID3D11Multithread = context.device_context.cast()?;
        let _ = unsafe { shared.SetMultithreadProtected(true) };
        Ok(Self { flags: context.flags, textures_made: 0, skipped: 0 })
    }

    /// Must return quickly: Windows skips the next frame if this one is held
    /// for more than a few milliseconds. So this only starts a copy on the GPU.
    fn on_frame_arrived(
        &mut self,
        frame: &mut Frame,
        _: InternalCaptureControl,
    ) -> Result<(), BoxError> {
        if (frame.width(), frame.height()) != self.flags.size {
            return Err("the screen resolution changed".into());
        }
        let time = frame.timestamp()?.Duration;
        let Some(texture) = self.free_texture(frame)? else {
            self.skipped += 1; // the previous frame stays longer
            return Ok(());
        };
        let context = frame.device_context().clone();
        unsafe {
            context.CopyResource(&texture, frame.as_raw_texture());
            context.Flush();
        }
        self.flags
            .frames
            .send(Message::Frame { time, texture, context })
            .map_err(|_| "the video encoder stopped".into())
    }
}

/// Waits for the GPU copy, then stores the pixels without row padding.
fn read_texture(
    context: &ID3D11DeviceContext,
    texture: &ID3D11Texture2D,
    (width, height): (u32, u32),
    pixels: &mut Vec<u8>,
) -> windows::core::Result<()> {
    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
    loop {
        // Asking without waiting keeps the context free for the capture thread.
        let flags = D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32;
        match unsafe { context.Map(texture, 0, D3D11_MAP_READ, flags, Some(&mut mapped)) } {
            Ok(()) => break,
            Err(error) if error.code() == DXGI_ERROR_WAS_STILL_DRAWING => {
                thread::sleep(Duration::from_millis(1));
            }
            Err(error) => return Err(error),
        }
    }
    let (row, pitch) = (width as usize * 4, mapped.RowPitch as usize);
    // Mapped memory holds `height` rows of `pitch` bytes until `Unmap`.
    let data = unsafe {
        std::slice::from_raw_parts(mapped.pData.cast::<u8>(), pitch * (height as usize - 1) + row)
    };
    pixels.clear();
    for line in data.chunks(pitch) {
        pixels.extend_from_slice(&line[..row]);
    }
    unsafe { context.Unmap(texture, 0) };
    Ok(())
}

/// Writes frames at a constant rate. Returns the time of the first one.
fn write_video(
    mut encoder: Encoder,
    messages: &Receiver<Message>,
    recycle: &Sender<ID3D11Texture2D>,
    size: (u32, u32),
) -> Result<i64> {
    let mut start = None;
    let mut written = 0;
    let mut pixels = Vec::new();
    let mut result = Ok(());
    for message in messages {
        let (Message::Frame { time, .. } | Message::Stop { time }) = message;
        let start = *start.get_or_insert(time);
        let tick = (clock::seconds(time - start) * f64::from(FPS)).round() as i64;
        // Repeat the previous frame up to the time of this one.
        while written < tick && result.is_ok() {
            result = encoder.write(&pixels).context("writing the video");
            written += 1;
        }
        let Message::Frame { texture, context, .. } = message else { break };
        if result.is_ok() {
            result = read_texture(&context, &texture, size, &mut pixels).context("reading a frame");
        }
        if result.is_err() {
            break;
        }
        let _ = recycle.send(texture);
    }
    // If writing failed, ffmpeg's own message is the useful one.
    encoder.finish()?;
    result?;
    start.context("no frame was captured")
}

pub struct ScreenCapture {
    control: CaptureControl<Handler, BoxError>,
    frames: Sender<Message>,
    writer: JoinHandle<Result<i64>>,
}

impl ScreenCapture {
    pub fn start(monitor: Monitor, size: (u32, u32), path: &Path) -> Result<Self> {
        let encoder = Encoder::new(path, size, FPS, "bgra", Layout::Recording)?;
        let (frames, messages) = mpsc::channel();
        let (recycle, recycled) = mpsc::channel();
        let writer = thread::spawn(move || write_video(encoder, &messages, &recycle, size));

        let settings = Settings::new(
            monitor,
            CursorCaptureSettings::WithoutCursor,
            DrawBorderSettings::WithoutBorder,
            SecondaryWindowSettings::Default,
            MinimumUpdateIntervalSettings::Default,
            DirtyRegionSettings::Default,
            ColorFormat::Bgra8,
            Flags { frames: frames.clone(), recycled, size },
        );
        let control = Handler::start_free_threaded(settings)
            .map_err(|error| anyhow!("starting screen capture: {error}"))?;
        Ok(Self { control, frames, writer })
    }

    pub fn is_finished(&self) -> bool {
        self.control.is_finished() || self.writer.is_finished()
    }

    /// Finishes the video at time `end` and returns the time of its first
    /// frame. If capture failed earlier, what was recorded is still kept.
    pub fn stop(self, end: i64) -> Result<i64> {
        let handler = self.control.callback();
        if let Err(error) = self.control.stop() {
            eprintln!("screen capture: {error}");
        }
        let skipped = handler.lock().skipped;
        if skipped > 0 {
            eprintln!("warning: the encoder was too slow and skipped {skipped} frames");
        }
        let _ = self.frames.send(Message::Stop { time: end });
        drop(self.frames);
        self.writer.join().map_err(|_| anyhow!("the video thread crashed"))?
    }
}
