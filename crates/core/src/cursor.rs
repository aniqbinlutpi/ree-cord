//! Smooth cursor movement that still hits every click exactly.

use crate::project::Event;
use crate::zoom::Click;

/// Samples per second used for averaging.
const RATE: f64 = 240.0;
/// Seconds around a click over which the cursor settles on the clicked point.
const PIN: f64 = 0.08;

/// Cursor position for each video frame.
///
/// Averages the movement before and after each moment (a Gaussian blur over
/// time). Unlike live smoothing this does not lag behind the real mouse.
pub fn smooth(
    events: &[Event],
    clicks: &[Click],
    frames: usize,
    fps: f64,
    smoothing: f64,
) -> Vec<(f64, f64)> {
    let Some(first) = events.first() else { return Vec::new() };
    let reach = (smoothing * 3.0 * RATE).round() as i64;
    let weights: Vec<f64> = (-reach..=reach)
        .map(|i| {
            let z = i as f64 / RATE / smoothing.max(1e-9);
            (-0.5 * z * z).exp()
        })
        .collect();
    let total: f64 = weights.iter().sum();

    // The mouse stays where it is between events. One sample per 1/240 s,
    // with `reach` extra samples before the start and after the end.
    let last_sample = (frames as f64 / fps * RATE).ceil() as i64 + reach + 1;
    let (mut next, mut position) = (0, (first.x, first.y));
    let raw: Vec<(f64, f64)> = (-reach..=last_sample)
        .map(|i| {
            while next < events.len() && events[next].t <= i as f64 / RATE {
                position = (events[next].x, events[next].y);
                next += 1;
            }
            position
        })
        .collect();

    let mut nearest = 0;
    (0..frames)
        .map(|frame| {
            let t = frame as f64 / fps;
            let start = (t * RATE).round() as usize;
            let (mut x, mut y) = (0.0, 0.0);
            for (weight, point) in weights.iter().zip(&raw[start..]) {
                x += weight * point.0;
                y += weight * point.1;
            }
            (x, y) = (x / total, y / total);

            while nearest + 1 < clicks.len()
                && (clicks[nearest + 1].t - t).abs() <= (clicks[nearest].t - t).abs()
            {
                nearest += 1;
            }
            if let Some(click) = clicks.get(nearest) {
                let near = (1.0 - (click.t - t).abs() / PIN).max(0.0);
                let pull = near * near * (3.0 - 2.0 * near);
                x += (click.x - x) * pull;
                y += (click.y - y) * pull;
            }
            (x, y)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::EventKind::Move;

    fn moves(points: &[(f64, f64)]) -> Vec<Event> {
        points.iter().map(|(t, x)| Event { t: *t, kind: Move, x: *x, y: 7.0 }).collect()
    }

    #[test]
    fn a_still_mouse_stays_still() {
        let path = smooth(&moves(&[(0.0, 300.0)]), &[], 120, 60.0, 0.06);
        assert_eq!(path.len(), 120);
        assert!(path.iter().all(|p| (p.0 - 300.0).abs() < 1e-9 && (p.1 - 7.0).abs() < 1e-9));
    }

    #[test]
    fn a_jump_becomes_a_smooth_move_centred_on_it() {
        let path = smooth(&moves(&[(0.0, 0.0), (1.0, 100.0)]), &[], 120, 60.0, 0.06);
        assert!(path.windows(2).all(|p| (-1e-9..12.0).contains(&(p[1].0 - p[0].0))));
        assert!((path[60].0 - 50.0).abs() < 5.0, "{:?}", path[60]);
        assert!(path[30].0 < 0.1 && path[90].0 > 99.9);
    }

    #[test]
    fn hits_a_click_even_in_the_middle_of_fast_movement() {
        let points: Vec<(f64, f64)> =
            (0..=100).map(|i| (f64::from(i) / 100.0, f64::from(i * i) / 5.0)).collect();
        let click = Click { t: 0.5, end: 0.6, x: 500.0, y: 7.0 };
        let path = smooth(&moves(&points), &[click], 60, 60.0, 0.06);
        assert!((path[30].0 - 500.0).abs() < 1e-6);
    }

    #[test]
    fn smoothing_can_be_switched_off() {
        let path = smooth(&moves(&[(0.0, 0.0), (0.5, 100.0)]), &[], 60, 60.0, 0.0);
        assert_eq!((path[29].0, path[31].0), (0.0, 100.0));
    }

    #[test]
    fn no_events() {
        assert!(smooth(&[], &[], 60, 60.0, 0.06).is_empty());
    }
}
