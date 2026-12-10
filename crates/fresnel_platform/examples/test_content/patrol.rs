//! The test model walking back and forth along a line of the ground, facing where it walks: what the demos
//! showing it walk through the test scene's props share.

use std::error::Error;

use fresnel_app::{App, Position, SimulationTime};
use fresnel_assets::{Assets, PackedSprite, VirtualFileSystem, VirtualPath};
use fresnel_core::math::Vec2;
use fresnel_ecs::{Component, Query, Res, World};
use fresnel_render::AnimatedSprite;

/// The test model's description, in the content, and the animation it plays.
const MODEL: &str = "sprites/test_model/sprite.ron";
const WALK: &str = "walk";
/// Walking speed of the model, in meters per second: a person's.
const WALK_SPEED_M_PER_S: f32 = 1.4;

/// The line a model walks along, both ways.
#[derive(Clone, Copy, Debug)]
pub struct Line {
    /// The middle of the line.
    pub center: Vec2,
    /// The unit direction of the ground it walks towards first.
    pub direction: Vec2,
    /// How far it walks on each side of the center, in meters.
    pub half_length_m: f32,
}

/// The model walking back and forth along its line.
struct Patrol {
    line: Line,
    /// The unit direction of the ground it walks towards now.
    heading: Vec2,
}
impl Component for Patrol {}

/// Simulation: walks the models along their line, turning back at each end.
fn patrol(time: Res<SimulationTime>, mut walkers: Query<(&mut Position, &mut Patrol)>) {
    let step_m = WALK_SPEED_M_PER_S * time.step_secs();
    for (position, patrol) in walkers.iter_mut() {
        let walked = position.current.truncate() + patrol.heading * step_m;
        if (walked - patrol.line.center).dot(patrol.heading) >= patrol.line.half_length_m {
            patrol.heading = -patrol.heading;
        }
        position.current = walked.extend(0.0);
    }
}

/// Presentation: the models face where they walk.
fn face_patrol(mut walkers: Query<(&Patrol, &mut AnimatedSprite)>) {
    for (patrol, sprite) in walkers.iter_mut() {
        sprite.face(patrol.heading);
    }
}

/// Adds the systems walking the models (simulation) and turning them (presentation), each in its own stage.
pub fn add_systems(app: &mut App) {
    let (schedule, world) = app.simulation_mut();
    let stage = schedule.add_stage("demo.patrol");
    schedule.add_system(world, stage, "demo.patrol", patrol);

    let (schedule, world) = app.presentation_mut();
    let stage = schedule.add_stage("demo.face_patrol");
    schedule.add_system(world, stage, "demo.face_patrol", face_patrol);
}

/// Spawns the test model, loaded from `content` into `assets`, walking along `line` from its center.
pub fn spawn(
    world: &mut World,
    assets: &mut Assets<PackedSprite>,
    content: &VirtualFileSystem,
    line: Line,
) -> Result<(), Box<dyn Error>> {
    let model = assets.load(content, &VirtualPath::new(MODEL)?);
    world.spawn((
        Position::new(line.center.extend(0.0)),
        Patrol {
            line,
            heading: line.direction,
        },
        AnimatedSprite::new(model, WALK),
    ));
    Ok(())
}
