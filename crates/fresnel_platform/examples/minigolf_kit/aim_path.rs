//! The path the aim is drawn along (presentation): the direction of the shot, bending off every rail it meets at the
//! mirror angle, for as long as the aim is. A geometric path, not the physics' prediction (the path view, P): it
//! shows the directions the ball will take, not where it stops.
//!
//! A sphere of the ball's radius walks the path in short steps over the hole's static world. At each step it rises,
//! moves on level, then settles back onto the ground: it climbs and runs down slopes up to [`STEEPEST_GROUND`] (one
//! it runs into while level, at the foot of a slope, it moves on along), and anything steeper it runs into (a rail,
//! the post, the back of the kicker) is a wall, off which its direction is reflected about the wall's normal,
//! flattened to the ground. Over a drop steeper than that (the cup, the far side
//! of the kicker), it keeps its height instead of falling: the aim passes over the cup rather than bouncing off the
//! cup's wall inside it.

use fresnel_core::math::{Ray, Vec2, Vec3};
use fresnel_physics::StaticWorld;

/// How far the path goes between two looks at the ground, in meters, along the ground: short enough to follow the
/// hump's curve, and that the rise before each step stays well under a rail's height.
const STEP_M: f32 = 0.01;
/// The steepest ground the path climbs or runs down, rise over run: 45°. Anything steeper it runs into is a wall.
const STEEPEST_GROUND: f32 = 1.0;
/// Walls hit in one step before the path gives up on it, wedged in a corner: as many as the ball's move allows.
const MAX_HITS_PER_STEP: usize = 4;

/// A walk along the aim's path, from the ball.
pub struct AimPath<'w> {
    world: &'w StaticWorld,
    radius_m: f32,
    /// The center of the walking sphere.
    center: Vec3,
    /// The direction it walks in, on the ground, of length 1.
    direction: Vec2,
    /// How far it has walked, in meters, along the ground.
    walked_m: f32,
}

impl<'w> AimPath<'w> {
    /// A path leaving from `ball`, the center of a ball of radius `radius_m` resting on `world`, in `direction`.
    pub fn new(world: &'w StaticWorld, ball: Vec3, radius_m: f32, direction: Vec2) -> Self {
        Self {
            world,
            radius_m,
            center: ball,
            direction,
            walked_m: 0.0,
        }
    }

    /// Walks on to `distance_m` from the ball, along the ground, and returns the center of the walking sphere there.
    /// A distance already walked returns where the sphere is.
    pub fn walk_to(&mut self, distance_m: f32) -> Vec3 {
        while self.walked_m < distance_m {
            let step_m = STEP_M.min(distance_m - self.walked_m);
            self.step(step_m);
            self.walked_m += step_m;
        }
        self.center
    }

    /// Walks `length_m` further: rises by as much as the steepest ground would, moves on level, moving on along the
    /// ground it runs into and bouncing off the walls, then settles back onto the ground, or stays level over a drop.
    fn step(&mut self, length_m: f32) {
        let rise_m = length_m * STEEPEST_GROUND;
        let mut center = self.center + Vec3::Z * rise_m;
        let mut motion = self.direction.extend(0.0) * length_m;
        for _ in 0..MAX_HITS_PER_STEP {
            let Some(hit) = self.world.sweep_sphere(center, self.radius_m, motion) else {
                center += motion;
                break;
            };
            center += motion * hit.time;
            let left = motion * (1.0 - hit.time);
            let across = hit.normal.truncate();
            if across.length() <= STEEPEST_GROUND * hit.normal.z {
                // Ground, met at the foot of a slope or resting a hair into it after settling (a very short step
                // rises too little to clear it): the sphere moves on along it, its direction unchanged.
                motion = left - hit.normal * left.dot(hit.normal);
                continue;
            }
            // Moving into a wall, its normal leans against the motion: it is never vertical.
            let Some(wall) = across.try_normalize() else {
                break;
            };
            self.direction -= 2.0 * self.direction.dot(wall) * wall;
            motion = self.direction.extend(0.0) * left.truncate().length();
        }
        self.center = self.settle(center, rise_m);
    }

    /// Where the sphere centered on `center`, `rise_m` above where it was, settles: on the ground under it if it is
    /// no steeper below than the steepest ground; otherwise level with where it was.
    fn settle(&self, center: Vec3, rise_m: f32) -> Vec3 {
        let reach_m = self.radius_m + 2.0 * rise_m;
        self.world
            .cast_ray(Ray::new(center, -Vec3::Z))
            .filter(|hit| hit.distance_m <= reach_m)
            .map_or(center - Vec3::Z * rise_m, |hit| {
                hit.point + Vec3::Z * self.radius_m
            })
    }
}
