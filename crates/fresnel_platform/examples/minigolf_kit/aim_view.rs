//! The aim drawn in the hole (presentation): a row of glowing beads lying on the ground, leaving from the ball in the
//! direction of the shot, the longer and the warmer the stronger it is: up a slope, they climb it; at a rail, they
//! bend off it at the mirror angle, as the ball will (`aim_path`). They glow, so they read on the darkest felt, and
//! they are sprites: the rails and the post in front of them hide them.

use fresnel_app::Position;
use fresnel_assets::Handle;
use fresnel_core::math::{Ray, UVec2, Vec2, Vec3};
use fresnel_ecs::{Component, Query, Res, World};
use fresnel_input::Actions;
use fresnel_physics::{BallTuning, StaticWorld};
use fresnel_platform::WindowState;
use fresnel_render::{Camera, Color, Sprite, Texture};

use crate::aim::Aim;
use crate::aim_path::AimPath;

/// Beads of the strongest shot.
const MAX_BEADS: usize = 12;
/// Beads showing the gamepad's aim before the strength is charged, a shot of strength 0.
const DIRECTION_BEADS: usize = 3;
/// Meters between two beads: the strongest shot's row is 1.2 m long.
const BEAD_SPACING_M: f32 = 0.1;
/// Meters from the ball's center to the first bead: just clear of a ball of the rules, 42.7 mm across.
const FIRST_BEAD_M: f32 = 0.064;
/// A bead's width, in meters.
const BEAD_SIZE_M: f32 = 0.03;
/// The beads' color for a touch, and for the strongest shot, linear red, green and blue.
const WEAK: Vec3 = Vec3::new(0.55, 0.8, 1.0);
const STRONG: Vec3 = Vec3::new(1.0, 0.25, 0.03);
/// How far above the aim's path the ground under a bead is looked for, in meters: above the top of a rail or of the hump
/// beside the ball.
const GROUND_SEARCH_M: f32 = 0.3;
/// How bright the beads glow, in candelas per square meter: less than the ball, so that the tonemapper keeps their
/// color instead of rolling it off to white.
const BEAD_NITS: f32 = 4.0;

/// One of the aim's beads.
pub struct Bead;

impl Component for Bead {}

/// Spawns the aim's beads, drawn with `texture` (a disc), hidden.
pub fn spawn(world: &mut World, texture: Handle<Texture>) {
    for _ in 0..MAX_BEADS {
        world.spawn((
            Position::new(Vec3::ZERO),
            Bead,
            Sprite {
                anchor: Vec2::splat(0.5),
                emission_nits: BEAD_NITS,
                ..Sprite::new(texture, Vec2::ZERO)
            },
        ));
    }
}

/// Places the beads along the shot the player is aiming, and hides the others: a bead of no size shows nothing.
pub fn draw(
    actions: Res<Actions>,
    window: Res<WindowState>,
    camera: Res<Camera>,
    (aim, world, tuning): (Res<Aim>, Res<StaticWorld>, Res<BallTuning>),
    mut beads: Query<(&Bead, &mut Position, &mut Sprite)>,
) {
    let view = camera.view(UVec2::new(window.width(), window.height()));
    // The ball's radius is known once its settings are loaded; until then, it waits where it was put.
    let mut aimed = aim
        .ball()
        .zip(aim.shown(&actions, &view))
        .zip(tuning.settings())
        .map(|((ball, shot), settings)| {
            let path = AimPath::new(&world, ball, settings.radius_m, shot.direction);
            (shot, path)
        });
    let count = aimed
        .as_ref()
        .map_or(0, |(shot, _)| bead_count(shot.strength));
    for (index, (_, position, sprite)) in beads.iter_mut().enumerate() {
        let Some((shot, path)) = aimed.as_mut().filter(|_| index < count) else {
            sprite.size = Vec2::ZERO;
            continue;
        };
        // Lossless: a dozen beads.
        let distance_m = FIRST_BEAD_M + index as f32 * BEAD_SPACING_M;
        position.teleport(on_ground(&world, path.walk_to(distance_m)));
        let color = WEAK.lerp(STRONG, shot.strength);
        sprite.tint = Color::new(color.x, color.y, color.z);
        sprite.size = Vec2::splat(BEAD_SIZE_M);
    }
}

/// A bead above or below `point` lying on the ground: on what is under it, or at `point` over nothing.
fn on_ground(world: &StaticWorld, point: Vec3) -> Vec3 {
    let above = point + Vec3::Z * GROUND_SEARCH_M;
    world
        .cast_ray(Ray::new(above, -Vec3::Z))
        .map_or(point, |hit| hit.point + Vec3::Z * (BEAD_SIZE_M / 2.0))
}

/// How many beads show a shot of `strength`: one per twelfth of the strongest shot, from the first; a few for the
/// direction alone.
fn bead_count(strength: f32) -> usize {
    if strength <= 0.0 {
        return DIRECTION_BEADS;
    }
    // Lossless: at most a dozen.
    let beads = (strength * MAX_BEADS as f32).ceil() as usize;
    beads.clamp(1, MAX_BEADS)
}
