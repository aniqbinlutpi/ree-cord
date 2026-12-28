//! Screen and mouse recording. Windows only for now.

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use self::windows::{Recorder, allow_ctrl_c, enable_dpi_awareness};
