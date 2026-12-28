//! The performance counter in 100 ns units: the same clock Windows uses to
//! timestamp captured frames, so clicks and frames can be compared directly.

use std::sync::OnceLock;

use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

const UNITS_PER_SECOND: i64 = 10_000_000;

pub fn now() -> i64 {
    static FREQUENCY: OnceLock<i64> = OnceLock::new();
    // Neither call can fail on Windows XP or later.
    let frequency = *FREQUENCY.get_or_init(|| {
        let mut value = 0;
        let _ = unsafe { QueryPerformanceFrequency(&mut value) };
        value
    });
    let mut ticks = 0;
    let _ = unsafe { QueryPerformanceCounter(&mut ticks) };
    (i128::from(ticks) * i128::from(UNITS_PER_SECOND) / i128::from(frequency)) as i64
}

pub fn seconds(units: i64) -> f64 {
    units as f64 / UNITS_PER_SECOND as f64
}
