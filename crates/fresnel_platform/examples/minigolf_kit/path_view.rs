//! The path of the shot being aimed (presentation): the ball rolled tick by tick over the hole's static world by the
//! simulation's own code, from where it rests, each hit's normal drawn in the color of its surface. Shot, the ball
//! follows it exactly. Hidden at first, since its lines, drawn over everything, would hide the aim's beads; P shows
//! or hides it.

use fresnel_app::SimulationTime;
use fresnel_core::info;
use fresnel_core::math::{UVec2, Vec3};
use fresnel_ecs::{Res, ResMut, Resource, World};
use fresnel_input::{Actions, Bindings, ButtonAction, ButtonInput, KeyCode};
use fresnel_physics::{StaticWorld, SweepHit};
use fresnel_platform::WindowState;
use fresnel_render::{Camera, Color, DebugLines};

use crate::aim::Aim;
use crate::ball::{self, Motion, Shot};
use crate::collision_view::surface_color;

const SWITCH_PATH: ButtonAction = ButtonAction::new("demo.switch_path");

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

/// Adds what the view needs to `world`, the path hidden.
pub fn insert(world: &mut World) {
    world.insert_resource(PathView { is_shown: false });
    info!("P shows or hides the path of the shot being aimed, each hit's normal drawn");
}

/// Applies P, then draws the path of the shot being aimed, after the collision view cleared the lines.
pub fn draw(
    (actions, window, camera): (Res<Actions>, Res<WindowState>, Res<Camera>),
    time: Res<SimulationTime>,
    aim: Res<Aim>,
    mut view: ResMut<PathView>,
    world: Res<StaticWorld>,
    mut lines: ResMut<DebugLines>,
) {
    if actions.just_pressed(SWITCH_PATH) {
        view.is_shown = !view.is_shown;
    }
    if !view.is_shown {
        return;
    }
    let camera_view = camera.view(UVec2::new(window.width(), window.height()));
    let Some((start, shot)) = aim.ball().zip(aim.shown(&actions, &camera_view)) else {
        return;
    };
    draw_path(&world, start, shot, time.step_secs(), &mut lines);
}

/// Rolls the ball from `start` after `shot`, one tick of `step_secs` at a time as the simulation does, until it
/// stops or falls off the hole, drawing its path and its hits.
fn draw_path(world: &StaticWorld, start: Vec3, shot: Shot, step_secs: f32, lines: &mut DebugLines) {
    let mut center = start;
    let mut motion = Motion::of(shot);
    while !motion.has_stopped() && !ball::has_fallen(center) {
        let from = center;
        ball::roll(world, &mut center, &mut motion, step_secs, &mut |hit| {
            push_hit(hit, world, lines);
        });
        lines.push(from, center, PATH_COLOR);
    }
}

/// Draws `hit`'s normal from its point, in the color of its surface.
fn push_hit(hit: &SweepHit, world: &StaticWorld, lines: &mut DebugLines) {
    let color = surface_color(world.surface_name(hit.surface));
    lines.push(hit.point, hit.point + hit.normal * NORMAL_LENGTH_M, color);
}
