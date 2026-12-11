//! The path of the shot being aimed (presentation): the ball rolled tick by tick over the hole's static world by the
//! simulation's own code (`Ball::advance`), from where it rests, each bounce marked in the color of the surface it
//! bounced off. Shot, the ball follows it exactly. Hidden at first, since its lines, drawn over everything, would
//! hide the aim's beads; P shows or hides it.

use fresnel_app::SimulationTime;
use fresnel_core::info;
use fresnel_core::math::{UVec2, Vec3};
use fresnel_ecs::{Res, ResMut, Resource, World};
use fresnel_input::{Actions, Bindings, ButtonAction, ButtonInput, KeyCode};
use fresnel_physics::{Ball, BallEvent, BallTuning, StaticWorld};
use fresnel_platform::WindowState;
use fresnel_render::{Camera, Color, DebugLines};

use crate::aim::Aim;
use crate::ball::Shot;
use crate::collision_view::surface_color;
use crate::replay::has_fallen;

const SWITCH_PATH: ButtonAction = ButtonAction::new("demo.switch_path");

/// Height of the mark of a bounce, above the ball's center, in meters.
const BOUNCE_MARK_M: f32 = 0.04;
/// Longest path drawn, in ticks: a ball that never comes to rest (rolling down a slope its surface cannot hold, on and
/// on) is drawn for that long.
const MAX_TICKS: usize = 1_800;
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
    info!("P shows or hides the path of the shot being aimed, each bounce marked");
}

/// Applies P, then draws the path of the shot being aimed, after the collision view cleared the lines.
pub fn draw(
    (actions, window, camera): (Res<Actions>, Res<WindowState>, Res<Camera>),
    time: Res<SimulationTime>,
    aim: Res<Aim>,
    mut view: ResMut<PathView>,
    (world, tuning): (Res<StaticWorld>, Res<BallTuning>),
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
    draw_path(&world, &tuning, start, shot, time.step_secs(), &mut lines);
}

/// Rolls the ball from `start` after `shot`, one tick of `step_secs` at a time as the simulation does, until it
/// comes to rest or falls off the hole, drawing its path and its bounces.
fn draw_path(
    world: &StaticWorld,
    tuning: &BallTuning,
    start: Vec3,
    shot: Shot,
    step_secs: f32,
    lines: &mut DebugLines,
) {
    let mut center = start;
    let mut ball = Ball::new();
    ball.shoot(shot.velocity());
    for _ in 0..MAX_TICKS {
        if ball.is_at_rest() || has_fallen(center) {
            return;
        }
        let from = center;
        ball.advance(&mut center, world, tuning, step_secs, &mut |event| {
            if let BallEvent::Contact { surface, .. } = event {
                let color = surface_color(world.surface_name(surface));
                lines.push(from, from + Vec3::Z * BOUNCE_MARK_M, color);
            }
        });
        lines.push(from, center, PATH_COLOR);
    }
}
