//! The sparks: colored point lights flying through the hall in straight lines, bouncing off its floor, its sides
//! and a ceiling, like embers or a volley of spells; or, with `--spots` or `--areas`, spot lights or small area lights
//! of the same lumens shining down ([`SparkLights`]), to measure what they cost next to point lights. Simulation:
//! they move at each tick, and are replaced when the player orders another number of them ([`SpawnSparks`]).

use std::f32::consts::TAU;

use fresnel_app::{App, InputCommands, Position, RngStream, RngStreamName, SimulationTime};
use fresnel_core::Rng;
use fresnel_core::math::Vec3;
use fresnel_ecs::{Commands, Component, Entity, Query, Res, Resource, With, World};
use fresnel_render::{AreaLight, Color, PointLight, SpotLight};

use crate::hall::HALF_SIDE_M;

/// Meters above the floor the sparks fly between.
const LOWEST_M: f32 = 0.2;
const HIGHEST_M: f32 = 2.5;
/// Speeds of the sparks, meters per second: from drifting embers to thrown spells.
const SLOWEST_M_PER_S: f32 = 0.5;
const FASTEST_M_PER_S: f32 = 4.0;
/// Meters the sparks' light reaches.
const RANGE_M: f32 = 1.0;
/// Lumens of every spark together: however many they are, the hall is about as bright.
const TOTAL_LUMENS: f32 = 10_000.0;
/// How much brighter or dimmer than its share a spark is, at most: the brightest are kept beyond the limits.
const BRIGHTNESS_SPREAD: f32 = 0.5;
/// The sparks' colors: embers, fire, arcane, frost, venom, blood.
const COLORS: [Color; 6] = [
    Color::new(1.0, 0.45, 0.1),
    Color::new(1.0, 0.85, 0.4),
    Color::new(0.7, 0.3, 1.0),
    Color::new(0.3, 0.7, 1.0),
    Color::new(0.4, 1.0, 0.3),
    Color::new(1.0, 0.15, 0.2),
];

/// The full angle of the spot lights' cones, degrees: wide, so that each lights a pool around itself as a point
/// light lights a sphere.
const SPOT_CONE_DEG: f32 = 120.0;

/// The side of the area lights' squares, meters: a small lamp's panel.
const AREA_SIDE_M: f32 = 0.3;

/// The kind of light the sparks are, a resource of the demo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SparkLights {
    #[default]
    Point,
    /// Spot lights shining straight down, in cones of [`SPOT_CONE_DEG`].
    Spot,
    /// Squares of [`AREA_SIDE_M`] lit underneath.
    Area,
}
impl Resource for SparkLights {}

/// Randomness of the sparks' starts, directions, speeds, colors and brightness.
struct SparkRng;
impl RngStreamName for SparkRng {
    const NAME: &'static str = "demo.sparks";
}

/// An order to replace the sparks with `count` new ones. Seen by the next tick.
#[derive(Clone, Copy)]
pub struct SpawnSparks {
    pub count: u32,
}

/// A spark, flying at `velocity`, meters per second.
struct Spark {
    velocity: Vec3,
}
impl Component for Spark {}

/// The streams, the order of `count` sparks for the first tick, and the systems.
pub fn add(app: &mut App, count: u32) {
    app.add_rng_stream::<SparkRng>();
    app.add_input_stream::<SpawnSparks>();
    app.send_input(SpawnSparks { count });
    let (schedule, world) = app.simulation_mut();
    let stage = schedule.add_stage("demo.sparks");
    schedule.add_system(world, stage, "demo.spawn_sparks", spawn);
    schedule.add_system(world, stage, "demo.move_sparks", fly);
}

/// Applies the tick's last order, if any: every spark goes, `count` new ones come.
fn spawn(
    orders: Res<InputCommands<SpawnSparks>>,
    sparks: Query<Entity, With<Spark>>,
    mut commands: Commands,
) {
    let Some(&SpawnSparks { count }) = orders.current().last() else {
        return;
    };
    for spark in sparks.iter() {
        commands.despawn(spark);
    }
    commands.add(move |world| spawn_sparks(world, count));
}

fn spawn_sparks(world: &mut World, count: u32) {
    let mut rng = world
        .remove_resource::<RngStream<SparkRng>>()
        .expect("added with the systems");
    let lights = world.resource::<SparkLights>().copied().unwrap_or_default();
    let share_lm = TOTAL_LUMENS / count.max(1) as f32;
    for _ in 0..count {
        let (position, spark, light) = spark(&mut rng, share_lm);
        match lights {
            SparkLights::Point => world.spawn((position, spark, light)),
            SparkLights::Spot => {
                let spot = SpotLight::new(light.color, light.intensity_lm, light.range_m)
                    .with_cone(SPOT_CONE_DEG.to_radians(), SpotLight::DEFAULT_CONE_BLEND);
                world.spawn((position, spark, spot))
            }
            SparkLights::Area => {
                let area = AreaLight::new(
                    light.color,
                    light.intensity_lm,
                    light.range_m,
                    AREA_SIDE_M,
                    AREA_SIDE_M,
                );
                world.spawn((position, spark, area))
            }
        };
    }
    world.insert_resource(rng);
}

/// A spark somewhere in the hall, flying any way, of one of [`COLORS`], about `share_lm` lumens.
fn spark(rng: &mut Rng, share_lm: f32) -> (Position, Spark, PointLight) {
    let start = Vec3::new(
        rng.range_f32(-HALF_SIDE_M..HALF_SIDE_M),
        rng.range_f32(-HALF_SIDE_M..HALF_SIDE_M),
        rng.range_f32(LOWEST_M..HIGHEST_M),
    );
    let heading = rng.range_f32(0.0..TAU);
    let climb = rng.range_f32(-1.0..1.0);
    let direction = Vec3::new(heading.cos(), heading.sin(), climb).normalize();
    let speed = rng.range_f32(SLOWEST_M_PER_S..FASTEST_M_PER_S);
    let brightness = rng.range_f32(1.0 - BRIGHTNESS_SPREAD..1.0 + BRIGHTNESS_SPREAD);
    let color = COLORS[rng.below(COLORS.len() as u32) as usize];
    (
        Position::new(start),
        Spark {
            velocity: direction * speed,
        },
        PointLight::new(color, share_lm * brightness, RANGE_M),
    )
}

/// Moves the sparks, bouncing off the hall's sides, its floor and its ceiling.
fn fly(time: Res<SimulationTime>, mut sparks: Query<(&mut Position, &mut Spark)>) {
    let low = Vec3::new(-HALF_SIDE_M, -HALF_SIDE_M, LOWEST_M);
    let high = Vec3::new(HALF_SIDE_M, HALF_SIDE_M, HIGHEST_M);
    let step_secs = time.step_secs();
    for (position, spark) in sparks.iter_mut() {
        let moved = position.current + spark.velocity * step_secs;
        let outside = moved.cmplt(low) | moved.cmpgt(high);
        spark.velocity = Vec3::select(outside, -spark.velocity, spark.velocity);
        position.current = moved.clamp(low, high);
    }
}
