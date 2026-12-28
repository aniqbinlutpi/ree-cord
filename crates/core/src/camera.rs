//! Decides which part of the screen is visible in each video frame.

use crate::settings::Zoom;
use crate::spring::Spring;
use crate::zoom::Segment;

/// The visible part of the screen: `1 / zoom` of its size, around `x`, `y`
/// (in screen pixels).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub x: f64,
    pub y: f64,
    pub zoom: f64,
}

/// Spring steps per second. Fixed, so the same input gives the same video.
const RATE: u32 = 240;

/// One axis of the camera. `focus` is where the view would be centred at full
/// zoom; it always keeps the view inside the screen.
struct Axis {
    size: f64,
    target: f64,
    focus: Spring,
}

impl Axis {
    fn new(size: f64) -> Self {
        Self { size, target: size / 2.0, focus: Spring::at_rest(size / 2.0) }
    }

    fn clamp(&self, value: f64, level: f64) -> f64 {
        let half = self.size / level / 2.0;
        value.clamp(half, self.size - half)
    }

    /// Moves the target just far enough that `point` is not in the margin.
    fn include(&mut self, point: f64, settings: &Zoom) {
        let reach = self.size / settings.level * (0.5 - settings.margin);
        let target = self.target.clamp(point - reach, point + reach);
        self.target = self.clamp(target, settings.level);
    }

    /// Drags the view along if the cursor outruns it.
    fn keep_visible(&mut self, point: f64, level: f64) {
        let reach = self.size / level * 0.48;
        self.focus.value = self.focus.value.clamp(point - reach, point + reach);
    }

    fn center(&self, zoom: f64, level: f64) -> f64 {
        let middle = self.size / 2.0;
        if level <= 1.0 {
            return middle;
        }
        // Scaling the offset this way zooms towards one fixed point, and the
        // view cannot leave the screen at any zoom in between.
        let amount = (1.0 - 1.0 / zoom) / (1.0 - 1.0 / level);
        middle + (self.clamp(self.focus.value, level) - middle) * amount
    }
}

/// `cursor` is the cursor position for each video frame.
pub fn path(
    segments: &[Segment],
    cursor: &[(f64, f64)],
    size: (u32, u32),
    fps: u32,
    settings: &Zoom,
) -> Vec<View> {
    let steps = (RATE / fps).max(1);
    let dt = 1.0 / f64::from(steps * fps);
    let level = settings.level;
    let mut x = Axis::new(f64::from(size.0));
    let mut y = Axis::new(f64::from(size.1));
    let mut zoom = Spring::at_rest(1.0);
    let mut entered = None;
    let mut index = 0;

    // A spring trails a moving target by 2 / speed seconds. Aiming at where the
    // cursor will be by then cancels that out.
    let look_ahead = (2.0 / settings.pan_speed * f64::from(fps)).round() as usize;

    let mut views = Vec::with_capacity(cursor.len());
    for frame in 0..cursor.len() {
        let t = frame as f64 / f64::from(fps);
        while index < segments.len() && t >= segments[index].end {
            index += 1;
        }
        let upcoming = segments.get(index);
        let segment = upcoming.filter(|segment| t >= segment.start);

        // Still zooming out from the last segment: turn towards the next one.
        if let Some(first) = upcoming.map(|segment| segment.clicks[0])
            && segment.is_none()
            && first.t - t <= settings.pan_lead
        {
            x.target = x.clamp(first.x, level);
            y.target = y.clamp(first.y, level);
        }

        if let Some(segment) = segment {
            if entered != Some(index) {
                entered = Some(index);
                let first = segment.clicks[0];
                x.target = x.clamp(first.x, level);
                y.target = y.clamp(first.y, level);
                if zoom.value < 1.001 {
                    // Fully zoomed out, so jumping there is invisible.
                    x.focus = Spring::at_rest(x.target);
                    y.focus = Spring::at_rest(y.target);
                }
            }
            // Head for the next click early, so it is in view when it happens.
            let next = segment.clicks.iter().find(|click| click.t >= t);
            if let Some(click) = next.filter(|click| click.t - t <= settings.pan_lead) {
                x.include(click.x, settings);
                y.include(click.y, settings);
            }
            // The cursor comes last because it matters most: the view must not
            // leave for the next click before the cursor does. Before the first
            // click it may still be far away, and zooming in shows it anyway.
            if t >= segment.clicks[0].t {
                let (ahead_x, ahead_y) = cursor[(frame + look_ahead).min(cursor.len() - 1)];
                x.include(ahead_x, settings);
                y.include(ahead_y, settings);
            }
        }

        let zoom_target = if segment.is_some() { level } else { 1.0 };
        // Frame 0 shows the starting state.
        for _ in 0..if frame == 0 { 0 } else { steps } {
            zoom.step(zoom_target, settings.zoom_speed, dt);
            x.focus.step(x.target, settings.pan_speed, dt);
            y.focus.step(y.target, settings.pan_speed, dt);
        }
        if segment.is_some_and(|segment| t >= segment.clicks[0].t) {
            x.keep_visible(cursor[frame].0, level);
            y.keep_visible(cursor[frame].1, level);
        }
        let zoom = zoom.value.clamp(1.0, level);
        views.push(View { x: x.center(zoom, level), y: y.center(zoom, level), zoom });
    }
    views
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zoom::{Click, segments};

    const SIZE: (u32, u32) = (2560, 1440);
    const FPS: u32 = 60;

    /// Camera for clicks at (time, x, y). The cursor travels to each point in at
    /// most 0.6 s and arrives 0.1 s before the click.
    fn film(points: &[(f64, f64, f64)], duration: f64) -> Vec<View> {
        let settings = Zoom::for_tests();
        let clicks: Vec<Click> =
            points.iter().map(|&(t, x, y)| Click { t, end: t, x, y }).collect();
        let cursor: Vec<(f64, f64)> = (0..(duration * f64::from(FPS)) as usize)
            .map(|frame| {
                let t = frame as f64 / f64::from(FPS);
                let next = points.iter().position(|p| p.0 - 0.1 > t).unwrap_or(points.len());
                let Some(from) = points.get(next.max(1) - 1) else { return (0.0, 0.0) };
                let to = points.get(next).unwrap_or(from);
                let travel = (to.0 - from.0 - 0.1).clamp(0.01, 0.6);
                let s = ((t - (to.0 - 0.1 - travel)) / travel).clamp(0.0, 1.0);
                let s = s * s * (3.0 - 2.0 * s);
                (from.1 + (to.1 - from.1) * s, from.2 + (to.2 - from.2) * s)
            })
            .collect();
        let views = path(&segments(&clicks, duration, &settings), &cursor, SIZE, FPS, &settings);
        assert_eq!(views.len(), cursor.len());
        check(&views);
        for &(t, x, y) in points {
            // At the very start there was no time to zoom, and that is fine.
            let view = views[((t * f64::from(FPS)) as usize).min(views.len() - 1)];
            assert!(shows(view, x, y), "click at {t} s is out of view: {view:?}");
        }
        for (frame, (view, point)) in views.iter().zip(&cursor).enumerate() {
            assert!(shows(*view, point.0, point.1), "cursor lost in frame {frame}: {view:?}");
        }
        views
    }

    fn shows(view: View, x: f64, y: f64) -> bool {
        let half = (f64::from(SIZE.0) / view.zoom / 2.0, f64::from(SIZE.1) / view.zoom / 2.0);
        (view.x - x).abs() <= half.0 + 1e-6 && (view.y - y).abs() <= half.1 + 1e-6
    }

    /// The view stays inside the screen and never jumps.
    fn check(views: &[View]) {
        for view in views {
            assert!((1.0..=1.8).contains(&view.zoom), "{view:?}");
            for (x, y) in [(0.0, 0.0), (f64::from(SIZE.0), f64::from(SIZE.1))] {
                let half =
                    (f64::from(SIZE.0) / view.zoom / 2.0, f64::from(SIZE.1) / view.zoom / 2.0);
                assert!((view.x - x).abs() >= half.0 - 1e-6, "left the screen: {view:?}");
                assert!((view.y - y).abs() >= half.1 - 1e-6, "left the screen: {view:?}");
            }
        }
        for pair in views.windows(2) {
            assert!((pair[1].zoom - pair[0].zoom).abs() < 0.06, "zoom jump: {pair:?}");
            assert!((pair[1].x - pair[0].x).abs() < 80.0, "jump: {pair:?}");
            assert!((pair[1].y - pair[0].y).abs() < 80.0, "jump: {pair:?}");
        }
    }

    fn peak(views: &[View]) -> f64 {
        views.iter().map(|view| view.zoom).fold(1.0, f64::max)
    }

    #[test]
    fn no_clicks_shows_the_whole_screen() {
        let views = film(&[], 3.0);
        assert!(views.iter().all(|view| view.zoom == 1.0));
        let cursor = vec![(5.0, 5.0); 60];
        let views = path(&[], &cursor, SIZE, FPS, &Zoom::for_tests());
        assert!(views.iter().all(|view| *view == View { x: 1280.0, y: 720.0, zoom: 1.0 }));
    }

    #[test]
    fn one_click_zooms_in_and_out_again() {
        let views = film(&[(3.0, 1280.0, 720.0)], 8.0);
        assert_eq!(views[150].zoom, 1.0);
        assert!(peak(&views) > 1.75);
        assert!(views[views.len() - 1].zoom < 1.001);
    }

    #[test]
    fn a_fast_burst_zooms_once() {
        let points: Vec<_> = (0..6).map(|i| (3.0 + f64::from(i) * 0.15, 900.0, 500.0)).collect();
        let views = film(&points, 9.0);
        let rises = views.windows(2).filter(|v| v[0].zoom <= 1.4 && v[1].zoom > 1.4).count();
        assert_eq!(rises, 1);
    }

    #[test]
    fn distant_clicks_pan_without_zooming_out() {
        let views = film(&[(3.0, 100.0, 100.0), (4.5, 2500.0, 1400.0)], 9.0);
        assert!(views[195..360].iter().all(|view| view.zoom > 1.6));
        assert!(views[210].x < 800.0 && views[330].x > 1700.0);
    }

    #[test]
    fn corner_clicks_stay_inside_the_screen() {
        for (x, y) in [(0.0, 0.0), (2559.0, 0.0), (0.0, 1439.0), (2559.0, 1439.0)] {
            assert!(peak(&film(&[(3.0, x, y)], 7.0)) > 1.75);
        }
    }

    #[test]
    fn clicks_at_the_very_start_and_end() {
        let views = film(&[(0.0, 300.0, 300.0), (9.99, 2000.0, 900.0)], 10.0);
        assert_eq!(views[0].zoom, 1.0);
        assert!(views[60].zoom > 1.7);
        assert!(views[views.len() - 1].zoom > 1.2);
    }

    #[test]
    fn a_new_zoom_during_zoom_out_does_not_jump() {
        film(&[(3.0, 200.0, 200.0), (5.6, 2400.0, 1300.0)], 9.0);
    }

    #[test]
    fn same_input_gives_the_same_video() {
        let points = [(2.0, 300.0, 900.0), (3.5, 2000.0, 100.0)];
        assert_eq!(film(&points, 7.0), film(&points, 7.0));
    }

    #[test]
    fn follows_the_cursor_during_a_drag() {
        let settings = Zoom::for_tests();
        let drag = Click { t: 1.0, end: 4.0, x: 400.0, y: 700.0 };
        let cursor: Vec<(f64, f64)> = (0..360)
            .map(|f| (400.0 + ((f64::from(f) / 60.0 - 1.0) / 3.0).clamp(0.0, 1.0) * 1900.0, 700.0))
            .collect();
        let views = path(&segments(&[drag], 6.0, &settings), &cursor, SIZE, FPS, &settings);
        check(&views);
        for (view, point) in views.iter().zip(&cursor) {
            assert!(shows(*view, point.0, point.1));
        }
    }
}
