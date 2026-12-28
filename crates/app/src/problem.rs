//! Explains errors in plain words.

use std::io::{Error as IoError, ErrorKind};

pub fn explain(error: &anyhow::Error) -> String {
    // Errors from ffmpeg are only available as text.
    let details = format!("{error:#}");
    let says = |text: &str| details.to_lowercase().contains(text);
    let kind = error.chain().find_map(|cause| Some(cause.downcast_ref::<IoError>()?.kind()));

    let explanation = if kind == Some(ErrorKind::StorageFull) || says("no space left") {
        "The disk is full. Free some space or choose another disk, then try again."
    } else if says("ffmpeg was not found") {
        "FFmpeg is missing. Install it, then start ree-cord again."
    } else if says("os error 32") {
        "The file is open in another program. Close it there, or choose another name."
    } else if kind == Some(ErrorKind::PermissionDenied) || says("permission denied") {
        "ree-cord may not write there. Choose another folder, or close the file if it is open."
    } else if kind == Some(ErrorKind::NotFound) || says("no such file or directory") {
        "A file or folder is missing. It may have been moved, or its disk was disconnected."
    } else {
        return details;
    };
    format!("{explanation}\n\nDetails: {details}")
}

#[cfg(test)]
mod tests {
    use super::explain;
    use anyhow::{Context, anyhow};

    #[test]
    fn explains_a_full_disk() {
        let ffmpeg = anyhow!("ffmpeg failed (exit code: 1): Error muxing: No space left on device");
        assert!(explain(&ffmpeg.context("writing a.mp4")).starts_with("The disk is full"));
        let windows = std::io::Error::from_raw_os_error(112); // ERROR_DISK_FULL
        let error = Err::<(), _>(windows).context("saving").unwrap_err();
        assert!(explain(&error).starts_with("The disk is full"));
    }

    #[test]
    fn keeps_unknown_errors() {
        assert_eq!(explain(&anyhow!("inner").context("outer")), "outer: inner");
    }
}
