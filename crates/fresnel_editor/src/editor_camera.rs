//! The scene view's camera: the editor's own, moved and zoomed by the developer, independent of the game's.

use fresnel_core::math::{UVec2, Vec2, Vec3};
use fresnel_render::{Camera, CameraView};

/// The closest zoom: the view's height, in meters, at most this small (a few pebbles).
const MIN_VIEW_HEIGHT_M: f32 = 0.5;
/// The farthest zoom: the view's height, in meters, at most this large (a whole level).
const MAX_VIEW_HEIGHT_M: f32 = 500.0;
/// How fast scrolling zooms: each point scrolled multiplies the view's height by e^-this (a wheel's notch, about
/// 50 points, zooms by about 10 %).
const ZOOM_PER_POINT: f32 = 0.002;
/// Framing leaves this much room around what it frames: the view is this many times as large.
const FRAME_MARGIN: f32 = 1.25;

/// The scene view's camera, at the game's angle, which the developer moves and zooms.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct EditorCamera {
    camera: Camera,
}

impl EditorCamera {
    /// Starts as `camera`: the game's angle, looking at its target.
    pub(crate) fn new(camera: Camera) -> Self {
        Self { camera }
    }

    pub(crate) fn camera(&self) -> Camera {
        self.camera
    }

    /// Moves the view so that what showed at pixel `from` of a viewport of `viewport` pixels shows at `to`: the
    /// scene follows the cursor dragging it.
    pub(crate) fn pan(&mut self, viewport: UVec2, from: Vec2, to: Vec2) {
        let view = self.camera.view(viewport);
        self.camera.target += anchor(&view, from) - anchor(&view, to);
    }

    /// Zooms in (`scroll` points up) or out (down), towards the point under pixel `cursor` of a viewport of
    /// `viewport` pixels, which stays under it; within the closest and the farthest zooms.
    pub(crate) fn zoom(&mut self, viewport: UVec2, cursor: Vec2, scroll: f32) {
        let before = anchor(&self.camera.view(viewport), cursor);
        self.camera.view_height = (self.camera.view_height * (-scroll * ZOOM_PER_POINT).exp())
            .clamp(MIN_VIEW_HEIGHT_M, MAX_VIEW_HEIGHT_M);
        let after = anchor(&self.camera.view(viewport), cursor);
        self.camera.target += before - after;
    }

    /// Frames `points` in a viewport of `viewport` pixels: looks at the middle of their bounds, zoomed so that they
    /// fill it, with a margin. Nothing changes without a point; a single point is only looked at.
    pub(crate) fn frame(&mut self, viewport: UVec2, points: impl IntoIterator<Item = Vec3>) {
        let Some((min, max)) = bounds(points) else {
            return;
        };
        self.camera.target = (min + max) / 2.0;
        let view = self.camera.view(viewport);
        let corners = (0..8).map(|corner| {
            let pick = |axis: usize| if corner & (1 << axis) == 0 { min } else { max };
            view.world_to_screen(Vec3::new(pick(0).x, pick(1).y, pick(2).z))
        });
        let (low, high) = corners.fold(
            (Vec2::splat(f32::INFINITY), Vec2::splat(f32::NEG_INFINITY)),
            |(low, high), pixel| (low.min(pixel), high.max(pixel)),
        );
        let fill = ((high - low) / viewport.max(UVec2::ONE).as_vec2()).max_element();
        if fill > 0.0 {
            self.camera.view_height = (self.camera.view_height * fill * FRAME_MARGIN)
                .clamp(MIN_VIEW_HEIGHT_M, MAX_VIEW_HEIGHT_M);
        }
    }
}

/// The point of the world that pixel `pixel` of `view` holds still while the camera moves: the ground under it,
/// or, when the camera sees the ground edge-on, the nearest point of the view under it.
fn anchor(view: &CameraView, pixel: Vec2) -> Vec3 {
    view.ground_point(pixel)
        .unwrap_or_else(|| view.screen_ray(pixel).origin())
}

/// The smallest and the largest coordinates of `points`, if there is one.
fn bounds(points: impl IntoIterator<Item = Vec3>) -> Option<(Vec3, Vec3)> {
    points.into_iter().fold(None, |bounds, point| match bounds {
        None => Some((point, point)),
        Some((min, max)) => Some((min.min(point), max.max(point))),
    })
}

#[cfg(test)]
mod tests {
    use fresnel_render::CameraAngle;

    use super::*;

    const VIEWPORT: UVec2 = UVec2::new(1600, 900);
    /// Largest rounding error accepted on screen positions, in pixels.
    const PIXEL_TOLERANCE: f32 = 0.05;

    fn camera() -> EditorCamera {
        EditorCamera::new(Camera {
            angle: CameraAngle::ISOMETRIC,
            ..Camera::default()
        })
    }

    fn screen(camera: &EditorCamera, point: Vec3) -> Vec2 {
        camera.camera().view(VIEWPORT).world_to_screen(point)
    }

    fn ground(camera: &EditorCamera, pixel: Vec2) -> Vec3 {
        camera
            .camera()
            .view(VIEWPORT)
            .ground_point(pixel)
            .expect("an isometric camera sees the ground")
    }

    fn assert_near(actual: Vec2, expected: Vec2) {
        assert!(
            actual.distance(expected) < PIXEL_TOLERANCE,
            "{actual} is not {expected}"
        );
    }

    #[test]
    fn panning_keeps_the_ground_under_the_cursor() {
        let mut camera = camera();
        let (from, to) = (Vec2::new(400.0, 300.0), Vec2::new(900.0, 650.0));
        let grabbed = ground(&camera, from);
        let height = camera.camera().target.z;
        camera.pan(VIEWPORT, from, to);
        assert_near(screen(&camera, grabbed), to);
        assert_eq!(
            camera.camera().target.z,
            height,
            "the view slides on the ground"
        );
    }

    #[test]
    fn zooming_keeps_the_point_under_the_cursor() {
        let mut camera = camera();
        let cursor = Vec2::new(1200.0, 200.0);
        let aimed = ground(&camera, cursor);
        let height = camera.camera().view_height;
        camera.zoom(VIEWPORT, cursor, 100.0);
        assert!(
            camera.camera().view_height < height,
            "scrolling up zooms in"
        );
        assert_near(screen(&camera, aimed), cursor);
        camera.zoom(VIEWPORT, cursor, -200.0);
        assert!(
            camera.camera().view_height > height,
            "scrolling down zooms out"
        );
    }

    #[test]
    fn zooming_stops_at_the_closest_and_the_farthest_views() {
        let mut camera = camera();
        let center = VIEWPORT.as_vec2() / 2.0;
        camera.zoom(VIEWPORT, center, 1e6);
        assert_eq!(camera.camera().view_height, MIN_VIEW_HEIGHT_M);
        camera.zoom(VIEWPORT, center, -1e6);
        assert_eq!(camera.camera().view_height, MAX_VIEW_HEIGHT_M);
    }

    #[test]
    fn framing_shows_every_point_with_a_margin() {
        let mut camera = camera();
        let points = [
            Vec3::new(10.0, 4.0, 0.0),
            Vec3::new(16.0, 9.0, 0.0),
            Vec3::new(12.0, 6.0, 2.0),
        ];
        camera.frame(VIEWPORT, points);
        assert_eq!(camera.camera().target, Vec3::new(13.0, 6.5, 1.0));
        let pixels = points.map(|point| screen(&camera, point));
        assert!(pixels.iter().all(|pixel| {
            pixel.cmpge(Vec2::ZERO).all() && pixel.cmple(VIEWPORT.as_vec2()).all()
        }));
        let left = pixels
            .iter()
            .map(|pixel| pixel.x)
            .fold(f32::INFINITY, f32::min);
        assert!(left > 0.0, "a margin is left");
    }

    #[test]
    fn framing_nothing_changes_nothing() {
        let mut camera = camera();
        let before = camera;
        camera.frame(VIEWPORT, []);
        assert_eq!(camera, before);
    }
}
