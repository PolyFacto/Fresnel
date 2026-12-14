//! What gizmos draw, in points, and the overlays drawn as gizmos draw them: lines, filled shapes (an arrow's head,
//! a square) and knobs. A mark with a handle is grabbed anywhere along it, and highlighted while the pointer is over
//! it or drags it; a guide only shows (a trigger zone's edges, the sun's horizon).

use egui::{Color32, Painter, Pos2, Shape, Stroke};

use super::Handle;

/// The width of a handle's lines, in points: thicker than the renderer's one-pixel debug lines.
const LINE_WIDTH: f32 = 2.0;
/// The width of a handle's lines under the pointer, in points.
const HOT_LINE_WIDTH: f32 = 3.5;
/// The width of a guide's lines, in points.
const GUIDE_WIDTH: f32 = 1.0;
/// A knob's radius, in points; larger under the pointer.
const KNOB_RADIUS: f32 = 5.0;
const HOT_KNOB_RADIUS: f32 = 7.0;
/// How far from a handle the pointer grabs it, in points.
const GRAB_REACH: f32 = 8.0;
/// How much of white a handle under the pointer takes, from its color.
const HOT_WHITENING: f32 = 0.5;

/// A mark of a gizmo, in points.
#[derive(Debug)]
pub(in crate::scene_view) struct Mark {
    /// What dragging it changes; `None` for a guide.
    pub(super) handle: Option<Handle>,
    color: Color32,
    segments: Vec<[Pos2; 2]>,
    /// A convex shape filled, if any.
    fill: Vec<Pos2>,
    knob: Option<Pos2>,
}

impl Mark {
    /// A handle, of `color`, nothing drawn yet.
    pub(super) fn handle(handle: Handle, color: Color32) -> Self {
        Self {
            handle: Some(handle),
            ..Self::guide(color)
        }
    }

    /// A guide, of `color`, nothing drawn yet.
    pub(super) fn guide(color: Color32) -> Self {
        Self {
            handle: None,
            color,
            segments: Vec::new(),
            fill: Vec::new(),
            knob: None,
        }
    }

    /// Draws a line from `from` to `to` too.
    pub(super) fn segment(mut self, from: Pos2, to: Pos2) -> Self {
        self.segments.push([from, to]);
        self
    }

    /// Draws the closed line through `points` too.
    pub(super) fn loop_through(mut self, points: impl IntoIterator<Item = Pos2>) -> Self {
        let points: Vec<Pos2> = points.into_iter().collect();
        let next = points.iter().cycle().skip(1);
        self.segments
            .extend(points.iter().zip(next).map(|(&from, &to)| [from, to]));
        self
    }

    /// Fills the convex shape of `corners`, in order.
    pub(super) fn fill(mut self, corners: Vec<Pos2>) -> Self {
        self.fill = corners;
        self
    }

    /// Draws a knob at `at`.
    pub(super) fn knob(mut self, at: Pos2) -> Self {
        self.knob = Some(at);
        self
    }

    /// How far `point` is from the mark, in points: 0 within it.
    fn distance(&self, point: Pos2) -> f32 {
        let lines = self
            .segments
            .iter()
            .map(|&[from, to]| distance_to_segment(point, from, to));
        let knob = self
            .knob
            .map(|knob| (knob.distance(point) - KNOB_RADIUS).max(0.0));
        let fill = is_inside(&self.fill, point).then_some(0.0);
        lines.chain(knob).chain(fill).fold(f32::INFINITY, f32::min)
    }

    /// Paints the mark with `painter`, highlighted if it is a handle and `is_hot`: under the pointer or dragged.
    pub(in crate::scene_view) fn paint(&self, painter: &Painter, is_hot: bool) {
        let (color, width, radius) = match (self.handle, is_hot) {
            (None, _) => (self.color, GUIDE_WIDTH, KNOB_RADIUS),
            (Some(_), false) => (self.color, LINE_WIDTH, KNOB_RADIUS),
            (Some(_), true) => (
                self.color.lerp_to_gamma(Color32::WHITE, HOT_WHITENING),
                HOT_LINE_WIDTH,
                HOT_KNOB_RADIUS,
            ),
        };
        for &segment in &self.segments {
            painter.line_segment(segment, Stroke::new(width, color));
        }
        if !self.fill.is_empty() {
            painter.add(Shape::convex_polygon(
                self.fill.clone(),
                color,
                Stroke::NONE,
            ));
        }
        if let Some(knob) = self.knob {
            painter.circle_filled(knob, radius, color);
        }
    }
}

/// The handle of the marks nearest `point`, within reach; of those as near, the one laid out last, painted on top (a
/// trigger zone's knob over an arrow).
pub(super) fn hot_handle(marks: &[Mark], point: Pos2) -> Option<Handle> {
    marks
        .iter()
        .rev()
        .filter_map(|mark| Some((mark.handle?, mark.distance(point))))
        .filter(|(_, distance)| *distance <= GRAB_REACH)
        .min_by(|(_, a), (_, b)| a.total_cmp(b))
        .map(|(handle, _)| handle)
}

/// The convex hull of `points`, its corners in turn: the outline of a convex solid seen on the screen from the
/// points of its edges, a turned box's or a cylinder's.
pub(super) fn convex_hull(mut points: Vec<Pos2>) -> Vec<Pos2> {
    points.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    points.dedup();
    if points.len() < 3 {
        return points;
    }
    // Andrew's monotone chain: one chain from the leftmost point to the rightmost, then one back, each keeping
    // only the points where it turns the same way.
    let turns_left =
        |a: Pos2, b: Pos2, c: Pos2| (b - a).x * (c - a).y - (b - a).y * (c - a).x > 0.0;
    let mut hull: Vec<Pos2> = Vec::with_capacity(points.len() + 1);
    let add = |hull: &mut Vec<Pos2>, point: Pos2, chain_start: usize| {
        while hull.len() >= chain_start + 2
            && !turns_left(hull[hull.len() - 2], hull[hull.len() - 1], point)
        {
            hull.pop();
        }
        hull.push(point);
    };
    for &point in &points {
        add(&mut hull, point, 0);
    }
    // The way back starts from the rightmost point, the first chain's last.
    let back_start = hull.len() - 1;
    for &point in points.iter().rev().skip(1) {
        add(&mut hull, point, back_start);
    }
    // The way back ends on the leftmost point, the first.
    hull.pop();
    hull
}

/// How far `point` is from the segment from `from` to `to`.
fn distance_to_segment(point: Pos2, from: Pos2, to: Pos2) -> f32 {
    let along = to - from;
    let length_sq = along.length_sq();
    let share = if length_sq > 0.0 {
        ((point - from).dot(along) / length_sq).clamp(0.0, 1.0)
    } else {
        0.0
    };
    point.distance(from + along * share)
}

/// Whether `point` is within the convex shape of `corners`, whichever way they turn.
fn is_inside(corners: &[Pos2], point: Pos2) -> bool {
    if corners.len() < 3 {
        return false;
    }
    // Which side of each edge the point is on: the same for every edge within the shape.
    let sides = || {
        let next = corners.iter().cycle().skip(1);
        corners.iter().zip(next).map(|(&from, &to)| {
            let (edge, offset) = (to - from, point - from);
            edge.x * offset.y - edge.y * offset.x
        })
    };
    sides().all(|side| side >= 0.0) || sides().all(|side| side <= 0.0)
}

#[cfg(test)]
mod tests {
    use egui::pos2;

    use super::*;

    #[test]
    fn the_nearest_handle_within_reach_is_hot() {
        let marks = [
            Mark::handle(Handle::Rotate, Color32::WHITE).segment(pos2(0.0, 0.0), pos2(100.0, 0.0)),
            Mark::handle(Handle::Range(4), Color32::WHITE).knob(pos2(50.0, 10.0)),
            Mark::guide(Color32::WHITE).segment(pos2(0.0, 6.0), pos2(100.0, 6.0)),
            Mark::handle(Handle::Cone(9), Color32::WHITE).fill(vec![
                pos2(200.0, 0.0),
                pos2(220.0, 0.0),
                pos2(220.0, 20.0),
            ]),
        ];
        assert_eq!(hot_handle(&marks, pos2(10.0, 3.0)), Some(Handle::Rotate));
        assert_eq!(hot_handle(&marks, pos2(50.0, 7.0)), Some(Handle::Range(4)));
        assert_eq!(hot_handle(&marks, pos2(215.0, 5.0)), Some(Handle::Cone(9)));
        assert_eq!(
            hot_handle(&marks, pos2(10.0, 30.0)),
            None,
            "guides are not grabbed"
        );
        let crossing = [
            Mark::handle(Handle::Rotate, Color32::WHITE).segment(pos2(0.0, 0.0), pos2(100.0, 0.0)),
            Mark::handle(Handle::Range(4), Color32::WHITE).knob(pos2(30.0, 0.0)),
        ];
        assert_eq!(
            hot_handle(&crossing, pos2(30.0, 0.0)),
            Some(Handle::Range(4)),
            "the knob painted over the line"
        );
    }

    #[test]
    fn the_hull_keeps_the_outer_corners_once_each() {
        let square = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
        let inside = [(5.0, 5.0), (5.0, 0.0), (0.0, 0.0)];
        let points = square
            .iter()
            .chain(&inside)
            .map(|&(x, y)| pos2(x, y))
            .collect();
        let hull = convex_hull(points);
        assert_eq!(hull.len(), 4, "{hull:?}");
        for (x, y) in square {
            assert!(hull.contains(&pos2(x, y)), "{hull:?}");
        }
        assert!(is_inside(&hull, pos2(5.0, 5.0)));
        assert_eq!(convex_hull(vec![pos2(1.0, 1.0)]), [pos2(1.0, 1.0)]);
    }

    #[test]
    fn a_closed_line_comes_back_to_its_start() {
        let mark = Mark::guide(Color32::WHITE).loop_through([
            pos2(0.0, 0.0),
            pos2(10.0, 0.0),
            pos2(10.0, 10.0),
        ]);
        assert_eq!(mark.segments.len(), 3);
        assert_eq!(mark.segments[2], [pos2(10.0, 10.0), pos2(0.0, 0.0)]);
    }
}
