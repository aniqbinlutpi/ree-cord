//! Decides which part of the screen is visible in each video frame.

use crate::settings::Zoom;
use crate::spring::Spring;
use crate::zoom::{Click, Segment, Target};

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

/// One axis of the camera.
///
/// The position is a share from 0 (view against the left or top edge) to 1
/// (against the other edge). Any share is inside the screen at any zoom, and
/// zooming with a constant share zooms towards one fixed point.
struct Axis {
    size: f64,
    target: f64,
    share: Spring,
}

impl Axis {
    fn new(size: f64) -> Self {
        Self { size, target: 0.5, share: Spring::at_rest(0.5) }
    }

    fn center(&self, share: f64, zoom: f64) -> f64 {
        self.size / 2.0 + (share - 0.5) * self.size * (1.0 - 1.0 / zoom)
    }

    /// The share that centres the view on `center`, not limited to the screen.
    fn share_for(&self, center: f64, level: f64) -> f64 {
        0.5 + (center - self.size / 2.0) / (self.size * (1.0 - 1.0 / level))
    }

    fn aim(&mut self, point: f64, level: f64) {
        self.target = self.share_for(point, level).clamp(0.0, 1.0);
    }

    /// Moves the target just far enough that `point` is not in the margin.
    fn include(&mut self, point: f64, level: f64, margin: f64) {
        let reach = self.size / level * (0.5 - margin);
        let center = self.center(self.target, level);
        self.aim(center.clamp(point - reach, point + reach), level);
    }

    /// Drags the view along if the cursor outruns it.
    fn keep_visible(&mut self, point: f64, level: f64) {
        let reach = self.size / level * 0.48;
        let center = self.center(self.share.value, level);
        self.share.value = self.share_for(center.clamp(point - reach, point + reach), level);
    }
}

/// Where a zoom starts looking, and from when on it follows the cursor.
#[derive(Clone, Copy)]
struct Anchor {
    t: f64,
    x: f64,
    y: f64,
}

fn anchor(
    segment: &Segment,
    clicks: &[Click],
    cursor: &[(f64, f64)],
    look_ahead: usize,
    fps: u32,
    settings: &Zoom,
) -> Anchor {
    if let Target::Fixed { x, y } = segment.target {
        return Anchor { t: segment.start, x, y };
    }
    // Usually a click is about to happen, and that is the thing to show.
    let soon = segment.start..=(segment.start + settings.lead.max(1.0)).min(segment.end);
    if let Some(click) = clicks.iter().find(|click| soon.contains(&click.t)) {
        return Anchor { t: click.t, x: click.x, y: click.y };
    }
    let frame = (segment.start * f64::from(fps)) as usize + look_ahead;
    let (x, y) = cursor[frame.min(cursor.len() - 1)];
    Anchor { t: segment.start, x, y }
}

/// `cursor` is the cursor position for each video frame. `segments` must be in
/// time order without overlaps, see [`crate::zoom::tidy`].
pub fn path(
    segments: &[Segment],
    clicks: &[Click],
    cursor: &[(f64, f64)],
    size: (u32, u32),
    fps: u32,
    settings: &Zoom,
) -> Vec<View> {
    let steps = (RATE / fps).max(1);
    let dt = 1.0 / f64::from(steps * fps);
    // A spring trails a moving target by 2 / speed seconds. Aiming at where the
    // cursor will be by then cancels that out.
    let look_ahead = (2.0 / settings.pan_speed * f64::from(fps)).round() as usize;

    // A level of 1 shows the whole screen, so there is nothing to do for it.
    let zooms: Vec<(Segment, Anchor)> = segments
        .iter()
        .filter(|segment| segment.level > 1.001 && !cursor.is_empty())
        .map(|s| (*s, anchor(s, clicks, cursor, look_ahead, fps, settings)))
        .collect();
    let mut x = Axis::new(f64::from(size.0));
    let mut y = Axis::new(f64::from(size.1));
    let mut zoom = Spring::at_rest(1.0);
    let mut entered = None;
    let mut index = 0;

    let mut views = Vec::with_capacity(cursor.len());
    for frame in 0..cursor.len() {
        let t = frame as f64 / f64::from(fps);
        while index < zooms.len() && t >= zooms[index].0.end {
            index += 1;
        }
        let upcoming = zooms.get(index);
        let current = upcoming.filter(|(segment, _)| t >= segment.start);

        // Still zooming out from the last segment: turn towards the next one.
        if let Some((segment, anchor)) = upcoming
            && current.is_none()
            && anchor.t - t <= settings.pan_lead
        {
            x.aim(anchor.x, segment.level);
            y.aim(anchor.y, segment.level);
        }

        let mut follow = false;
        if let Some((segment, anchor)) = current {
            let level = segment.level;
            if entered != Some(index) {
                entered = Some(index);
                x.aim(anchor.x, level);
                y.aim(anchor.y, level);
                if zoom.value < 1.001 {
                    // Fully zoomed out, so jumping there is invisible.
                    x.share = Spring::at_rest(x.target);
                    y.share = Spring::at_rest(y.target);
                }
            }
            if segment.target == Target::Follow {
                // Head for the next click early, so it is in view when it happens.
                let next = clicks.iter().find(|c| c.t >= t && c.t <= segment.end);
                if let Some(click) = next.filter(|click| click.t - t <= settings.pan_lead) {
                    x.include(click.x, level, settings.margin);
                    y.include(click.y, level, settings.margin);
                }
                // The cursor comes last because it matters most: the view must
                // not leave for the next click before the cursor does. Before
                // the first click it may still be far away, and zooming in
                // shows it anyway.
                follow = t >= anchor.t;
                if follow {
                    let (ahead_x, ahead_y) = cursor[(frame + look_ahead).min(cursor.len() - 1)];
                    x.include(ahead_x, level, settings.margin);
                    y.include(ahead_y, level, settings.margin);
                }
            }
        }

        let level = current.map_or(1.0, |(segment, _)| segment.level);
        // Frame 0 shows the starting state.
        for _ in 0..if frame == 0 { 0 } else { steps } {
            zoom.step(level, settings.zoom_speed, dt);
            x.share.step(x.target, settings.pan_speed, dt);
            y.share.step(y.target, settings.pan_speed, dt);
        }
        if follow {
            x.keep_visible(cursor[frame].0, level);
            y.keep_visible(cursor[frame].1, level);
        }
        let zoom = zoom.value.max(1.0);
        views.push(View {
            x: x.center(x.share.value.clamp(0.0, 1.0), zoom),
            y: y.center(y.share.value.clamp(0.0, 1.0), zoom),
            zoom,
        });
    }
    views
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zoom::segments;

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
        let views =
            path(&segments(&clicks, duration, &settings), &clicks, &cursor, SIZE, FPS, &settings);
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
        let views = path(&[], &[], &cursor, SIZE, FPS, &Zoom::for_tests());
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
        let views =
            path(&segments(&[drag], 6.0, &settings), &[drag], &cursor, SIZE, FPS, &settings);
        check(&views);
        for (view, point) in views.iter().zip(&cursor) {
            assert!(shows(*view, point.0, point.1));
        }
    }

    fn manual(zooms: &[Segment], cursor: &[(f64, f64)]) -> Vec<View> {
        path(zooms, &[], cursor, SIZE, FPS, &Zoom::for_tests())
    }

    #[test]
    fn a_fixed_zoom_ignores_the_cursor() {
        let target = Target::Fixed { x: 1500.0, y: 600.0 };
        let zoom = Segment { start: 1.0, end: 4.0, level: 3.0, target };
        let cursor: Vec<(f64, f64)> = (0..300).map(|f| (f64::from(f) * 8.0, 100.0)).collect();
        let view = manual(&[zoom], &cursor)[230];
        assert!((view.x - 1500.0).abs() < 1.0 && (view.y - 600.0).abs() < 1.0, "{view:?}");
        assert!((view.zoom - 3.0).abs() < 0.01);
    }

    #[test]
    fn a_zoom_without_clicks_follows_the_cursor() {
        let zoom = Segment { start: 1.0, end: 5.0, level: 2.5, target: Target::Follow };
        let cursor: Vec<(f64, f64)> =
            (0..360).map(|f| (200.0 + f64::from(f) * 6.0, 1300.0)).collect();
        for (view, point) in manual(&[zoom], &cursor)[60..300].iter().zip(&cursor[60..300]) {
            assert!(shows(*view, point.0, point.1), "{view:?} {point:?}");
        }
    }

    #[test]
    fn touching_zooms_with_different_levels_do_not_jump() {
        let zoom = |start, level, x| Segment {
            start,
            end: start + 2.0,
            level,
            target: Target::Fixed { x, y: 700.0 },
        };
        let zooms = [zoom(1.0, 1.3, 100.0), zoom(3.0, 5.0, 2500.0), zoom(5.0, 1.0, 0.0)];
        let views = manual(&zooms, &[(0.0, 0.0); 480]);
        for pair in views.windows(2) {
            assert!((pair[1].zoom / pair[0].zoom - 1.0).abs() < 0.1, "{pair:?}");
            assert!((pair[1].x - pair[0].x).abs() < 120.0, "{pair:?}");
        }
        assert!(views[479].zoom < 1.01);
    }
}
