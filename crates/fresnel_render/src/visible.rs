//! The sprites in view: the rectangle of the screen a target shows, the area of the ground under
//! it that the spatial index is asked for, and whether the image of a sprite covers part of it.

use fresnel_math::{IsoProjection, ScreenPos, Vec2, WorldPos};
use fresnel_spatial::GroundRect;

use crate::batch::SpriteInstance;
use crate::view::{View, size_to_vec2};

/// A rectangle of the screen, in reference pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ScreenRect {
    /// The top left corner.
    pub(crate) min: Vec2,
    /// The bottom right corner.
    pub(crate) max: Vec2,
}

impl ScreenRect {
    /// The rectangle of the screen that `view` shows on a target of `target_size` pixels.
    pub(crate) fn shown(view: &View, target_size: (u32, u32)) -> Self {
        let origin = Vec2::from(view.origin_px);
        Self {
            min: -origin / view.scale,
            max: (size_to_vec2(target_size) - origin) / view.scale,
        }
    }

    /// The same rectangle, `margin` reference pixels wider on each side.
    pub(crate) fn grown(self, margin: f32) -> Self {
        Self {
            min: self.min - margin,
            max: self.max + margin,
        }
    }

    /// Whether the image of `instance` covers part of the rectangle.
    pub(crate) fn overlaps(&self, instance: &SpriteInstance) -> bool {
        let min = Vec2::from(instance.origin);
        self.overlaps_box(min, min + Vec2::from(instance.size))
    }

    /// Whether the box from `min` to `max` covers part of the rectangle. A box with a corner that
    /// is not a number covers none of it.
    pub(crate) fn overlaps_box(&self, min: Vec2, max: Vec2) -> bool {
        min.cmplt(self.max).all() && max.cmpgt(self.min).all()
    }

    /// The smallest area of the ground plane that holds every point of height `0` projected into
    /// the rectangle by `projection`.
    ///
    /// The rectangle of the screen covers a diamond of the ground: the area is the rectangle
    /// around it.
    pub(crate) fn ground_under(&self, projection: &IsoProjection) -> GroundRect {
        let corners = [
            self.min,
            Vec2::new(self.max.x, self.min.y),
            self.max,
            Vec2::new(self.min.x, self.max.y),
        ]
        .map(|corner| projection.to_world(ScreenPos(corner), 0.0).0.truncate());
        let (min, max) = corners
            .iter()
            .fold((corners[0], corners[0]), |(min, max), &corner| {
                (min.min(corner), max.max(corner))
            });
        GroundRect::new(min, max)
    }
}

/// How far the image of `instance`, drawn at `position`, reaches from the point of the ground
/// under `position`, along the width or the height of the screen, in reference pixels.
pub(crate) fn reach(
    projection: &IsoProjection,
    position: WorldPos,
    instance: &SpriteInstance,
) -> f32 {
    let ground = projection
        .to_screen(WorldPos::new(position.0.x, position.0.y, 0.0))
        .0;
    let min = Vec2::from(instance.origin);
    let max = min + Vec2::from(instance.size);
    (ground - min).abs().max((max - ground).abs()).max_element()
}

#[cfg(test)]
mod tests {
    use fresnel_math::Vec3;

    use super::*;

    fn projection() -> IsoProjection {
        IsoProjection::new(Vec2::new(128.0, 64.0), 64.0)
    }

    /// The instance of an image of `size` reference pixels whose top left corner is at `origin`.
    fn instance(origin: Vec2, size: Vec2) -> SpriteInstance {
        SpriteInstance {
            origin: origin.to_array(),
            size: size.to_array(),
            depth: [0.0; 2],
            uv: [0.0, 0.0, 1.0, 1.0],
        }
    }

    #[test]
    fn shown_is_the_reference_resolution_around_the_camera() {
        let camera = ScreenPos::new(300.0, -120.0);
        let view = View::new((1920, 1080), (1920, 1080), camera);
        let shown = ScreenRect::shown(&view, (1920, 1080));
        assert_eq!(shown.min, Vec2::new(-660.0, -660.0));
        assert_eq!(shown.max, Vec2::new(1260.0, 420.0));
    }

    #[test]
    fn a_larger_screen_shows_more_of_the_world() {
        // The Steam Deck: the width fits, and 1200 reference pixels of height are shown.
        let view = View::new((1280, 800), (1920, 1080), ScreenPos::new(0.0, 0.0));
        let shown = ScreenRect::shown(&view, (1280, 800));
        let size = shown.max - shown.min;
        assert!((size - Vec2::new(1920.0, 1200.0)).abs().max_element() < 1e-3);
    }

    #[test]
    fn overlaps_needs_a_pixel_in_common() {
        let shown = ScreenRect {
            min: Vec2::ZERO,
            max: Vec2::new(100.0, 50.0),
        };
        let size = Vec2::new(10.0, 10.0);
        assert!(shown.overlaps(&instance(Vec2::new(-5.0, -5.0), size)));
        assert!(shown.overlaps(&instance(Vec2::new(95.0, 45.0), size)));
        // Touching an edge covers no pixel of the rectangle.
        assert!(!shown.overlaps(&instance(Vec2::new(-10.0, 20.0), size)));
        assert!(!shown.overlaps(&instance(Vec2::new(100.0, 20.0), size)));
        assert!(!shown.overlaps(&instance(Vec2::new(20.0, 50.0), size)));
        assert!(!shown.overlaps(&instance(Vec2::new(20.0, -10.0), size)));
        assert!(!shown.overlaps(&instance(Vec2::new(f32::NAN, 20.0), size)));
    }

    #[test]
    fn grown_widens_each_side() {
        let shown = ScreenRect {
            min: Vec2::ZERO,
            max: Vec2::new(100.0, 50.0),
        }
        .grown(20.0);
        assert_eq!(shown.min, Vec2::splat(-20.0));
        assert_eq!(shown.max, Vec2::new(120.0, 70.0));
    }

    #[test]
    fn ground_under_holds_every_point_projected_into_the_rectangle() {
        let projection = projection();
        let shown = ScreenRect {
            min: Vec2::new(-400.0, -300.0),
            max: Vec2::new(500.0, 200.0),
        };
        let area = shown.ground_under(&projection);
        for x in 0..=10u8 {
            for y in 0..=10u8 {
                let fraction = Vec2::new(f32::from(x), f32::from(y)) / 10.0;
                let screen = shown.min + (shown.max - shown.min) * fraction;
                let ground = projection.to_world(ScreenPos(screen), 0.0).0.truncate();
                let inside =
                    ground.cmpge(area.min - 1e-3).all() && ground.cmple(area.max + 1e-3).all();
                assert!(inside, "{screen} is out of {area:?}");
            }
        }
        // Each side of the area goes through a corner of the diamond: the top left corner of the
        // rectangle has the smallest `x`, the top right one the smallest `y`, and so on.
        let ground = |x: f32, y: f32| projection.to_world(ScreenPos::new(x, y), 0.0).0;
        assert_eq!(area.min.x, ground(-400.0, -300.0).x);
        assert_eq!(area.min.y, ground(500.0, -300.0).y);
        assert_eq!(area.max.x, ground(500.0, 200.0).x);
        assert_eq!(area.max.y, ground(-400.0, 200.0).y);
    }

    #[test]
    fn reach_measures_from_the_ground_under_the_position() {
        let projection = projection();
        // The point of the ground under the position projects to (0, 0); the position itself,
        // 2 units high, to (0, -128).
        let position = WorldPos(Vec3::new(0.0, 0.0, 2.0));
        // An image of 100×40 pixels, centred on the position.
        let centred = instance(Vec2::new(-50.0, -148.0), Vec2::new(100.0, 40.0));
        assert_eq!(reach(&projection, position, &centred), 148.0);
        // On the ground, its width is the furthest.
        let on_the_ground = instance(Vec2::new(-50.0, -20.0), Vec2::new(100.0, 40.0));
        assert_eq!(reach(&projection, WorldPos::ZERO, &on_the_ground), 50.0);
    }
}
