//! Tiles (docs/asset-pipeline.md#tiles): a model laid edge to edge with others of its like reaches a little under
//! its neighbors, so that no gap opens between two sprites drawn at positions between pixels. What reaches beyond
//! the tile ends somewhere, cut: the cut's faces lie under the neighbor's own surface and touch it along their top,
//! where both hold the same depth. The depth layers are compressed (ADR 0041), so either could win a pixel there,
//! and the cut's normals showed as dotted lines along the seams (issue #226).
//!
//! The packer therefore moves what lies beyond the tile farther from the camera, in both depth layers: the neighbor
//! always wins there, and what reaches beyond the tile shows only where there is no neighbor.

use fresnel_assets::ProjectSettings;
use fresnel_core::math::Vec2;

use crate::image::Rect;
use crate::sprite::RenderedSprite;

/// Meters beyond its tile from which a model is moved back: nearer, it is left alone, so that the pixels the
/// sprite shader filters at the tile's very edge, its mipmaps' included, hold the model's own depth.
const MARGIN_M: f32 = 0.02;
/// Meters along the view what lies beyond the tile is moved back by: ten times what compression changes of a depth
/// on average (docs/asset-pipeline.md#gpu-compression), and little enough to go unseen where a floor ends.
pub(crate) const PUSH_M: f32 = 0.05;

/// Where the pixels of a rendered sprite lie on the ground of its model, and which lie beyond its tile.
#[derive(Debug)]
pub(crate) struct Tile {
    /// How far from the model's origin, along its X and its Y, the model is left alone: half the tile and
    /// [`MARGIN_M`].
    kept_reach_m: Vec2,
    /// Meters of a rendered pixel's side.
    meters_per_px: f32,
    /// Where the anchor lies in a rendered frame, in pixels from the top left corner.
    anchor_px: Vec2,
    /// The sine and the cosine of the camera's elevation.
    elevation: (f32, f32),
    /// The camera's yaw, radians.
    camera_yaw: f32,
    /// Directions the sprite is rendered from.
    directions: u32,
    /// Meters along the view the depth layers' 0 and 1 stand for.
    depth_range_m: (f32, f32),
}

impl Tile {
    /// The tile of `tile_m` (its sides along the model's X and Y, centered on its origin) of `sprite`, rendered for
    /// a game of `project` settings.
    pub(crate) fn of(
        tile_m: (f32, f32),
        project: &ProjectSettings,
        sprite: &RenderedSprite,
    ) -> Self {
        let (anchor_x, anchor_y) = sprite.anchor_px;
        Self {
            kept_reach_m: Vec2::from(tile_m) / 2.0 + MARGIN_M,
            meters_per_px: 1.0 / (project.pixels_per_meter * sprite.supersampling as f32),
            anchor_px: Vec2::new(anchor_x as f32, anchor_y as f32),
            elevation: project.camera_elevation.sin_cos(),
            camera_yaw: project.camera_yaw,
            directions: sprite.directions,
            depth_range_m: sprite.depth_range_m,
        }
    }

    /// Moves back by [`PUSH_M`] the `values` (the depth layer's or the back depth layer's, row after row) of the
    /// pixels of `region` of a frame seen from `direction` that show the model beyond its tile, as `depth`, the
    /// depth layer's values there, places them. A value stops at the layer's farthest.
    pub(crate) fn push_back(
        &self,
        direction: u32,
        region: Rect,
        depth: &[f32],
        values: &mut [f32],
    ) {
        let (near_m, far_m) = self.depth_range_m;
        let span_m = far_m - near_m;
        let push = PUSH_M / span_m;
        let (sine, cosine) = self.elevation;
        // The model stands on a turntable turned by π less its heading (`face` in `render_sprites.py`), under a
        // camera facing its yaw: from the ground as the camera sees it, to the model's.
        let heading = direction as f32 * std::f32::consts::TAU / self.directions as f32;
        let to_model = Vec2::from_angle(heading - std::f32::consts::PI - self.camera_yaw);
        let rows = depth.chunks_exact(region.width as usize);
        let pushed_rows = values.chunks_exact_mut(region.width as usize);
        for ((y, row), pushed_row) in (region.y..).zip(rows).zip(pushed_rows) {
            // Meters up the screen from the anchor, at the pixel's center.
            let up_m = (self.anchor_px.y - (y as f32 + 0.5)) * self.meters_per_px;
            for ((x, &depth), value) in (region.x..).zip(row).zip(pushed_row) {
                let right_m = (x as f32 + 0.5 - self.anchor_px.x) * self.meters_per_px;
                let along_view_m = near_m + span_m * depth;
                // On the ground: to the camera's right, and away from it.
                let seen = Vec2::new(right_m, sine * up_m + cosine * along_view_m);
                let on_model = to_model.rotate(seen);
                if on_model.abs().cmpgt(self.kept_reach_m).any() {
                    *value = (*value + push).min(1.0);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::{FRAC_PI_4, FRAC_PI_6, PI, TAU};

    use fresnel_core::math::Vec3;

    use super::*;

    const PIXELS_PER_METER: f32 = 64.0;
    const SIZE_PX: u32 = 256;
    const DEPTH_RANGE_M: (f32, f32) = (-2.0, 2.0);
    const DIRECTIONS: u32 = 8;

    fn project() -> ProjectSettings {
        ProjectSettings {
            camera_elevation: FRAC_PI_6,
            camera_yaw: FRAC_PI_4,
            sprite_directions: DIRECTIONS,
            pixels_per_meter: PIXELS_PER_METER,
        }
    }

    fn sprite() -> RenderedSprite {
        RenderedSprite {
            size_px: (SIZE_PX, SIZE_PX),
            anchor_px: (SIZE_PX / 2, SIZE_PX / 2),
            supersampling: 1,
            depth_range_m: DEPTH_RANGE_M,
            directions: DIRECTIONS,
            animations: Vec::new(),
            model: None,
            shadow: fresnel_assets::ShadowCasting::default(),
            decal: false,
        }
    }

    /// Where the render script shows the point `on_model` of a model seen from `direction`: its pixel in the
    /// frame, and its value in the depth layer.
    fn rendered(on_model: Vec3, direction: u32) -> ((u32, u32), f32) {
        let project = project();
        let (sine, cosine) = project.camera_elevation.sin_cos();
        let (yaw_sine, yaw_cosine) = project.camera_yaw.sin_cos();
        let right = Vec3::new(yaw_cosine, -yaw_sine, 0.0);
        let forward = Vec3::new(yaw_sine * cosine, yaw_cosine * cosine, -sine);
        let up = right.cross(forward);
        let heading = direction as f32 * TAU / DIRECTIONS as f32;
        let turned = Vec2::from_angle(PI - heading).rotate(on_model.truncate());
        let world = turned.extend(on_model.z);
        let anchor = (SIZE_PX / 2) as f32;
        let pixel = (
            (anchor + world.dot(right) * PIXELS_PER_METER) as u32,
            (anchor - world.dot(up) * PIXELS_PER_METER) as u32,
        );
        let depth = (world.dot(forward) - DEPTH_RANGE_M.0) / (DEPTH_RANGE_M.1 - DEPTH_RANGE_M.0);
        (pixel, depth)
    }

    /// The depth of the pixel showing `on_model` from `direction`, as packed for a tile of 2 × 1 m, less its depth
    /// as rendered: in meters.
    fn pushed_m(on_model: Vec3, direction: u32) -> f32 {
        let tile = Tile::of((2.0, 1.0), &project(), &sprite());
        let ((x, y), depth) = rendered(on_model, direction);
        let region = Rect {
            x,
            y,
            width: 1,
            height: 1,
        };
        let mut values = [depth];
        tile.push_back(direction, region, &[depth], &mut values);
        (values[0] - depth) * (DEPTH_RANGE_M.1 - DEPTH_RANGE_M.0)
    }

    #[test]
    fn what_lies_beyond_the_tile_is_moved_back_from_every_direction() {
        for direction in 0..DIRECTIONS {
            for within in [
                Vec3::ZERO,
                Vec3::new(0.95, 0.45, 0.0),
                Vec3::new(-0.95, -0.45, 0.3),
            ] {
                let moved = pushed_m(within, direction);
                assert_eq!(moved, 0.0, "{within} from {direction}");
            }
            for beyond in [
                Vec3::new(1.06, 0.0, 0.0),
                Vec3::new(0.0, -0.56, 0.0),
                // Within the tile's width, beyond its depth: a tile's sides are its own.
                Vec3::new(0.7, 0.6, -0.1),
            ] {
                let moved = pushed_m(beyond, direction);
                assert!(
                    (moved - PUSH_M).abs() < 1e-4,
                    "{beyond} from {direction}: {moved}"
                );
            }
        }
    }

    #[test]
    fn the_models_edge_within_the_margin_is_left_alone() {
        assert_eq!(pushed_m(Vec3::new(1.0 + MARGIN_M / 2.0, 0.0, 0.0), 0), 0.0);
    }

    #[test]
    fn a_depth_moved_back_stops_at_the_layers_farthest() {
        let tile = Tile::of((0.1, 0.1), &project(), &sprite());
        let region = Rect {
            x: 0,
            y: 0,
            width: 1,
            height: 1,
        };
        let mut values = [0.999];
        tile.push_back(0, region, &[0.5], &mut values);
        assert_eq!(values, [1.0]);
    }
}
