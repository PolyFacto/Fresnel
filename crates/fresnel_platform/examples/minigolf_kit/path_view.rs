//! A shot's path over the hole's static world (docs/architecture/physics.md): a ball swept from the tee towards
//! the point of the hole under the cursor, found with a ray. It slides along the felt, pulled down a little at
//! each step, and bounces off the walls. Each hit draws its normal, colored by surface: straight up across the
//! seams and the diagonals of the felt, leaning over the crest of the hump, level against the rails. P shows or
//! hides it.
//!
//! Not the ball of the game (#117): no speed, no spin, no gravity, only the static world's queries.

use fresnel_core::info;
use fresnel_core::math::{UVec2, Vec3};
use fresnel_ecs::{Res, ResMut, Resource, World};
use fresnel_input::{Actions, Bindings, ButtonAction, ButtonInput, KeyCode};
use fresnel_physics::{StaticWorld, SweepHit};
use fresnel_platform::WindowState;
use fresnel_render::{Camera, Color, DebugLines};

use crate::collision_view::surface_color;

const SWITCH_PATH: ButtonAction = ButtonAction::new("demo.switch_path");

/// The middle of the tee mat of the hole's start piece, at the origin: where the ball starts.
const TEE: Vec3 = Vec3::new(0.0, -0.2, 0.103);
/// A ball of the rules: 42.7 mm across.
const BALL_RADIUS_M: f32 = 0.021_35;
/// How far the ball goes along its heading at each step, in meters.
const STEP_M: f32 = 0.02;
/// How far down it is pulled at each step, in meters: it stays on the felt, falls off the kicker and into the
/// cup.
const FALL_PER_STEP_M: f32 = 0.01;
/// Most hits a step slides along: a corner holds the ball between two walls and the felt.
const MAX_SLIDES: usize = 4;
/// Length of the path per meter from the tee to the point aimed at.
const PATH_PER_AIMED_M: f32 = 2.0;
/// Longest path, in meters.
const MAX_PATH_M: f32 = 20.0;
/// Height under which the ball has fallen off the hole, in meters: its path ends.
const FALLEN_M: f32 = -1.0;
/// A hit whose normal points up less than this (its Z) is a wall, which the ball bounces off; otherwise a floor,
/// which it slides along.
const WALL_MAX_NORMAL_Z: f32 = 0.5;
/// Length of the hits' normals as drawn, in meters.
const NORMAL_LENGTH_M: f32 = 0.04;
const PATH_COLOR: Color = Color::new(1.0, 1.0, 1.0);

/// Whether the shot's path is drawn.
pub struct PathView {
    is_shown: bool,
}

impl Resource for PathView {}

/// Binds P, by its place on the keyboard: the same key on QWERTY and AZERTY keyboards.
pub fn bind(bindings: &mut Bindings) {
    bindings.bind_button(SWITCH_PATH, ButtonInput::Key(KeyCode::KeyP));
}

/// Adds what the view needs to `world`, the path shown.
pub fn insert(world: &mut World) {
    world.insert_resource(PathView { is_shown: true });
    info!(
        "a shot's path from the tee towards the cursor, each hit's normal drawn; P hides or shows it"
    );
}

/// Applies P, then draws the path of a shot towards the point under the cursor, after the collision view
/// cleared the lines.
pub fn draw(
    actions: Res<Actions>,
    mut view: ResMut<PathView>,
    window: Res<WindowState>,
    camera: Res<Camera>,
    world: Res<StaticWorld>,
    mut lines: ResMut<DebugLines>,
) {
    if actions.just_pressed(SWITCH_PATH) {
        view.is_shown = !view.is_shown;
    }
    let Some(cursor) = window.cursor_position() else {
        return;
    };
    if !view.is_shown {
        return;
    }
    let ray = camera
        .view(UVec2::new(window.width(), window.height()))
        .screen_ray(cursor);
    // The hole under the cursor, or the tee's level beside it.
    let Some(aimed) = world
        .cast_ray(ray)
        .map(|hit| hit.point)
        .or_else(|| ray.intersect_plane(TEE, Vec3::Z))
    else {
        return;
    };
    let toward = (aimed - TEE) * Vec3::new(1.0, 1.0, 0.0);
    let Some(heading) = toward.try_normalize() else {
        return;
    };
    let length_m = (toward.length() * PATH_PER_AIMED_M).min(MAX_PATH_M);
    draw_path(&world, heading, length_m, &mut lines);
}

/// Sweeps the ball from the tee along `heading` for `length_m`, drawing its path and its hits.
fn draw_path(world: &StaticWorld, mut heading: Vec3, length_m: f32, lines: &mut DebugLines) {
    let mut center = TEE + Vec3::Z * BALL_RADIUS_M;
    // Lossless enough: a path is at most a thousand steps.
    let steps = (length_m / STEP_M) as usize;
    for _ in 0..steps {
        let start = center;
        let mut motion = heading * STEP_M - Vec3::Z * FALL_PER_STEP_M;
        for _ in 0..MAX_SLIDES {
            let Some(hit) = world.sweep_sphere(center, BALL_RADIUS_M, motion) else {
                center += motion;
                break;
            };
            center += motion * hit.time;
            push_hit(&hit, world, lines);
            let rest = motion * (1.0 - hit.time);
            if hit.normal.z < WALL_MAX_NORMAL_Z {
                // A wall: the ball bounces off it.
                heading = reflect(heading, hit.normal)
                    .with_z(0.0)
                    .normalize_or(heading);
                motion = reflect(rest, hit.normal);
            } else {
                // A floor: the ball slides along it.
                motion = rest - hit.normal * rest.dot(hit.normal);
            }
        }
        lines.push(start, center, PATH_COLOR);
        if center.z < FALLEN_M {
            return;
        }
    }
}

/// `vector` bounced off a surface of unit normal `normal`.
fn reflect(vector: Vec3, normal: Vec3) -> Vec3 {
    vector - normal * (2.0 * vector.dot(normal))
}

/// Draws `hit`'s normal from its point, in the color of its surface.
fn push_hit(hit: &SweepHit, world: &StaticWorld, lines: &mut DebugLines) {
    let color = surface_color(world.surface_name(hit.surface));
    lines.push(hit.point, hit.point + hit.normal * NORMAL_LENGTH_M, color);
}
