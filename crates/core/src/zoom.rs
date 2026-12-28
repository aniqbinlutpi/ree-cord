//! Turns clicks into zoom segments.

use serde::{Deserialize, Serialize};

use crate::project::{Event, EventKind, Project};
use crate::settings::Zoom;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Click {
    pub t: f64,
    /// When the button was released: later than `t` for a drag.
    pub end: f64,
    pub x: f64,
    pub y: f64,
}

/// A stretch of time during which the video is zoomed in.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Segment {
    pub start: f64,
    pub end: f64,
    pub level: f64,
    pub target: Target,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Target {
    /// Keep the clicks and the cursor in view.
    Follow,
    /// Stay at one point, in screen pixels.
    Fixed { x: f64, y: f64 },
}

/// Clicks on the recorded monitor. Clicks on other monitors are ignored.
pub fn clicks(project: &Project, events: &[Event]) -> Vec<Click> {
    let (width, height) = (f64::from(project.width), f64::from(project.height));
    let mut clicks: Vec<Click> = Vec::new();
    for event in events.iter().filter(|event| event.t <= project.duration) {
        let inside = (0.0..width).contains(&event.x) && (0.0..height).contains(&event.y);
        match event.kind {
            EventKind::Down if inside => {
                clicks.push(Click { t: event.t, end: event.t, x: event.x, y: event.y });
            }
            EventKind::Up => {
                if let Some(click) = clicks.last_mut()
                    && click.end == click.t
                {
                    click.end = event.t;
                }
            }
            _ => {}
        }
    }
    clicks
}

/// The automatic zooms.
pub fn segments(clicks: &[Click], duration: f64, settings: &Zoom) -> Vec<Segment> {
    let mut segments: Vec<Segment> = Vec::new();
    if !settings.enabled {
        return segments;
    }
    let mut last_click = f64::NEG_INFINITY;
    for click in clicks {
        let start = (click.t - settings.lead).max(0.0);
        let end = (click.end + settings.hold).min(duration);
        match segments.last_mut() {
            Some(last) if start <= last.end || click.t - last_click < settings.merge => {
                last.end = last.end.max(end);
            }
            _ => {
                segments.push(Segment { start, end, level: settings.level, target: Target::Follow })
            }
        }
        last_click = click.end;
    }
    segments
}

/// Puts zooms in time order and cuts off overlaps.
pub fn tidy(mut segments: Vec<Segment>) -> Vec<Segment> {
    segments.sort_by(|a, b| a.start.total_cmp(&b.start));
    for i in 1..segments.len() {
        segments[i - 1].end = segments[i - 1].end.min(segments[i].start);
    }
    segments.retain(|segment| segment.end > segment.start);
    segments
}

#[cfg(test)]
mod tests {
    use super::*;

    fn click(t: f64) -> Click {
        Click { t, end: t, x: 100.0, y: 100.0 }
    }

    fn times(clicks: &[f64], duration: f64) -> Vec<(f64, f64, usize)> {
        let clicks: Vec<Click> = clicks.iter().map(|t| click(*t)).collect();
        segments(&clicks, duration, &Zoom::for_tests())
            .iter()
            .map(|s| {
                let inside = clicks.iter().filter(|c| (s.start..=s.end).contains(&c.t)).count();
                ((s.start * 10.0).round() / 10.0, (s.end * 10.0).round() / 10.0, inside)
            })
            .collect()
    }

    #[test]
    fn no_clicks_no_zoom() {
        assert!(times(&[], 10.0).is_empty());
    }

    #[test]
    fn one_click() {
        assert_eq!(times(&[5.0], 10.0), [(4.7, 6.5, 1)]);
    }

    #[test]
    fn fast_burst_is_one_zoom() {
        assert_eq!(times(&[5.0, 5.2, 5.4, 7.0], 20.0), [(4.7, 8.5, 4)]);
    }

    #[test]
    fn clicks_far_apart_in_time_are_separate() {
        assert_eq!(times(&[2.0, 8.0], 20.0), [(1.7, 3.5, 1), (7.7, 9.5, 1)]);
    }

    #[test]
    fn zoom_stays_inside_the_recording() {
        assert_eq!(times(&[0.0, 10.0], 10.0), [(0.0, 1.5, 1), (9.7, 10.0, 1)]);
    }

    #[test]
    fn zoom_lasts_until_a_drag_ends() {
        let drag = Click { end: 9.0, ..click(5.0) };
        let result = segments(&[drag], 20.0, &Zoom::for_tests());
        assert_eq!((result.len(), result[0].end), (1, 10.5));
    }

    #[test]
    fn can_be_switched_off() {
        let settings = Zoom { enabled: false, ..Zoom::for_tests() };
        assert!(segments(&[click(5.0)], 10.0, &settings).is_empty());
    }

    #[test]
    fn ignores_clicks_on_other_monitors() {
        let project = Project::new(1920, 1080, 1.0, 10.0);
        let event = |t, kind, x| Event { t, kind, x, y: 5.0 };
        let events = [
            event(1.0, EventKind::Down, 2500.0),
            event(1.1, EventKind::Up, 2500.0),
            event(2.0, EventKind::Down, 50.0),
            event(2.1, EventKind::Up, 50.0),
        ];
        let found = clicks(&project, &events);
        assert_eq!(found, [Click { t: 2.0, end: 2.1, x: 50.0, y: 5.0 }]);
    }

    #[test]
    fn tidying_sorts_and_removes_overlaps() {
        let zoom = |start, end| Segment { start, end, level: 2.0, target: Target::Follow };
        let tidied = tidy(vec![zoom(5.0, 9.0), zoom(1.0, 6.0), zoom(5.0, 7.0)]);
        assert_eq!(tidied, [zoom(1.0, 5.0), zoom(5.0, 7.0)]);
    }
}
