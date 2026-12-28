//! Delivers the open recording's video to the web view, a piece at a time.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use tauri::http::{Request, Response, StatusCode, header};

/// The most to send per request. The web view asks again for the rest.
const PIECE: u64 = 4 * 1024 * 1024;

pub fn respond(path: Option<&Path>, request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    let failed = |status| Response::builder().status(status).body(Vec::new()).expect("valid");
    let Some(path) = path else { return failed(StatusCode::NOT_FOUND) };
    let range = request.headers().get(header::RANGE).and_then(|value| value.to_str().ok());
    match read(path, range) {
        Ok(Some((start, size, body))) => Response::builder()
            .status(StatusCode::PARTIAL_CONTENT)
            .header(header::CONTENT_TYPE, "video/mp4")
            .header(header::ACCEPT_RANGES, "bytes")
            .header(
                header::CONTENT_RANGE,
                format!("bytes {start}-{}/{size}", start + body.len() as u64 - 1),
            )
            // Every recording has the same address, so nothing may be reused.
            .header(header::CACHE_CONTROL, "no-store")
            // Without this, the page may play the video but not draw from it.
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .body(body)
            .expect("valid"),
        Ok(None) => failed(StatusCode::RANGE_NOT_SATISFIABLE),
        Err(_) => failed(StatusCode::INTERNAL_SERVER_ERROR),
    }
}

/// Returns the start, the size of the whole file, and the requested piece.
fn read(path: &Path, range: Option<&str>) -> std::io::Result<Option<(u64, u64, Vec<u8>)>> {
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    let Some((start, end)) = parse(range.unwrap_or("bytes=0-"), size) else { return Ok(None) };
    let length = (end - start + 1).min(PIECE);
    let mut body = Vec::with_capacity(length as usize);
    file.seek(SeekFrom::Start(start))?;
    file.take(length).read_to_end(&mut body)?;
    Ok(if body.is_empty() { None } else { Some((start, size, body)) })
}

/// First and last byte of a `Range` header with one range.
fn parse(range: &str, size: u64) -> Option<(u64, u64)> {
    let (start, end) = range.strip_prefix("bytes=")?.split_once('-')?;
    let last = size.checked_sub(1)?;
    let (start, end) = match (start.parse::<u64>(), end.parse::<u64>()) {
        (Ok(start), Ok(end)) => (start, end.min(last)),
        (Ok(start), Err(_)) if end.is_empty() => (start, last),
        (Err(_), Ok(count)) if start.is_empty() && count > 0 => (size.saturating_sub(count), last),
        _ => return None,
    };
    (start <= end).then_some((start, end))
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn ranges() {
        assert_eq!(parse("bytes=0-", 100), Some((0, 99)));
        assert_eq!(parse("bytes=10-19", 100), Some((10, 19)));
        assert_eq!(parse("bytes=90-500", 100), Some((90, 99)));
        assert_eq!(parse("bytes=-5", 100), Some((95, 99)));
        for bad in ["bytes=100-", "bytes=20-10", "bytes=-", "bytes=a-b", "bytes=0-1,3-4", "0-5"] {
            assert_eq!(parse(bad, 100), None, "{bad}");
        }
        assert_eq!(parse("bytes=0-", 0), None);
    }
}
