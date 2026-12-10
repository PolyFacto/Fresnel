//! The orbs: glowing balls of magic the walker fires, lighting what they pass, until they hit a pillar or a wall.
//! Simulation: they leave from the walker at each of its [`Shots`], fly straight, and vanish where they hit. They
//! cast no shadows: brighter than the fires near the camera, each would take a fire's shadows for its short flight
//! (docs/architecture/rendering.md#shadows).

use fresnel_app::{Position, SimulationTime};
use fresnel_core::math::{Vec2, Vec3};
use fresnel_ecs::{Commands, Component, Entity, Query, Res, Resource};
use fresnel_render::{AnimatedSprite, Color, PointLight};

use crate::nave::Nave;
use crate::player::Shots;

/// Meters above the ground the orbs fly: the walker's hands.
const HEIGHT_M: f32 = 1.0;
/// Meters ahead of the walker's axis an orb appears.
const LAUNCH_M: f32 = 0.45;
/// Speed of the orbs, meters per second.
const SPEED_M_PER_S: f32 = 7.0;
/// The orb's radius, meters (`ORB_RADIUS_M` of the test scene's script).
const RADIUS_M: f32 = 0.12;
/// The orb's light: cold blue, against the fires' orange, about a 25 W bulb, reaching a few meters.
const LIGHT: PointLight = PointLight::new(Color::new(0.35, 0.6, 1.0), 300.0, 5.0);
/// How bright the orb's glow is: the luminance of its white heart, candelas per square meter. A tenth of the fires'
/// flames: brighter, the tonemapper rolls its blue off to white, as it does the flames' heart (tried at 25, 80 and
/// 600).
const EMISSION_NITS: f32 = 10.0;

/// How an orb looks: the test scene's orb, glowing.
pub struct OrbSprite(pub AnimatedSprite);
impl Resource for OrbSprite {}

impl OrbSprite {
    /// The orb's `still` sprite, glowing as bright as [`EMISSION_NITS`].
    pub fn new(mut still: AnimatedSprite) -> Self {
        still.emission_nits = EMISSION_NITS;
        Self(still)
    }
}

/// An orb, flying at `velocity`, meters per second.
pub struct Orb {
    velocity: Vec3,
}
impl Component for Orb {}

/// Simulation: an orb for each shot of the tick, leaving from just ahead of the walker.
pub fn launch(shots: Res<Shots>, sprite: Res<OrbSprite>, mut commands: Commands) {
    for &(from, direction) in &shots.0 {
        let start = (from + direction * LAUNCH_M).extend(HEIGHT_M);
        commands.spawn((
            Position::new(start),
            Orb {
                velocity: direction.extend(0.0) * SPEED_M_PER_S,
            },
            LIGHT,
            sprite.0,
        ));
    }
}

/// Simulation: moves the orbs; those leaving the nave or hitting a pillar vanish.
pub fn fly(
    time: Res<SimulationTime>,
    nave: Res<Nave>,
    mut orbs: Query<(Entity, &mut Position, &Orb)>,
    mut commands: Commands,
) {
    for (entity, position, orb) in orbs.iter_mut() {
        let moved = position.current + orb.velocity * time.step_secs();
        let ground: Vec2 = moved.truncate();
        if !nave.contains(ground) || nave.pillar_near(ground, RADIUS_M).is_some() {
            commands.despawn(entity);
            continue;
        }
        position.current = moved;
    }
}
