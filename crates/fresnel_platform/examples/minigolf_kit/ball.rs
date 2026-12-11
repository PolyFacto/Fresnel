//! The demo's ball, a glowing marker the player shoots (simulation): it receives the shots as commands, rolls along
//! the hole's static world, slowing down until it stops, and records the last shot so that it can be replayed from
//! its command, landing at the same place, bit for bit.
//!
//! Not the ball of the game (#117): no gravity, no spin, no surfaces' friction. It moves along its heading at a speed
//! that drops steadily, pulled down a little as it goes so that it follows the felt, sliding along floors and bouncing
//! off walls, as the static world's sweeps find them. It follows the simulation's determinism rules
//! (docs/architecture/physics.md#determinism-rules): `+`, `−`, `×`, `÷` and `sqrt` alone.

use fresnel_app::{InputCommands, Position, SimulationTime};
use fresnel_assets::Handle;
use fresnel_core::info;
use fresnel_core::math::{Vec2, Vec3};
use fresnel_ecs::{Component, Query, Res, ResMut, Resource, World};
use fresnel_physics::{StaticWorld, SweepHit};
use fresnel_render::{Color, PointLight, Sprite, Texture};

/// The middle of the tee mat of the hole's start piece, at the origin: where the ball rests at first.
const TEE: Vec3 = Vec3::new(0.0, -0.2, 0.103);
/// A ball of the rules: 42.7 mm across.
pub const RADIUS_M: f32 = 0.021_35;
/// Speed of the strongest shot, in meters per second: from the tee, past the far end of the hole on the flat.
const MAX_SPEED_M_PER_S: f32 = 3.5;
/// How much speed the ball loses each second, in meters per second: the strongest shot rolls about 5 m.
const DECELERATION_M_PER_S2: f32 = 1.2;
/// Longest move swept at once, in meters: a few per tick at full speed, so that a bounce leaves at the right place.
const STEP_M: f32 = 0.02;
/// How far down the ball is pulled per meter it rolls: it stays on the felt, falls off the kicker and into the cup.
const FALL_PER_M: f32 = 0.5;
/// Most hits a step slides along: a corner holds the ball between two walls and the felt.
const MAX_SLIDES: usize = 4;
/// Height under which the ball has fallen off the hole, in meters.
const FALLEN_M: f32 = -1.0;
/// A hit whose normal points up less than this (its Z) is a wall, which the ball bounces off; otherwise a floor,
/// which it slides along.
const WALL_MAX_NORMAL_Z: f32 = 0.5;

/// The ball's glow: warm white, bright enough to bloom against the dusk.
const GLOW: Color = Color::new(1.0, 0.92, 0.8);
/// How bright the ball glows, in candelas per square meter.
const GLOW_NITS: f32 = 30.0;
/// The ball's light: a candle's worth of warm light around it, as in the game, where it lights the course.
const LIGHT: PointLight = PointLight::new(Color::new(1.0, 0.85, 0.65), 15.0, 1.5);

/// A shot: where the ball goes on the ground and how hard it is hit. What the input schedule sends, and what a replay
/// sends again.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    /// The direction on the ground, of length 1.
    pub direction: Vec2,
    /// From 0, a touch, to 1, the strongest shot.
    pub strength: f32,
}

/// The commands the player sends to the ball.
#[derive(Clone, Copy, Debug)]
pub enum BallCommand {
    /// Hits the ball, if it is at rest.
    Shoot(Shot),
    /// Puts the ball back where the last shot left from, and sends that shot again.
    Replay,
    /// Puts the ball back on the tee.
    Reset,
}

/// The ball rolling: where it heads, and how fast.
#[derive(Clone, Copy, Debug)]
pub struct Motion {
    /// The direction it rolls in, on the ground, of length 1: it turns when the ball bounces.
    heading: Vec3,
    speed_m_per_s: f32,
}

impl Motion {
    /// The ball's motion just after `shot`.
    pub fn of(shot: Shot) -> Self {
        Self {
            heading: shot.direction.normalize_or_zero().extend(0.0),
            speed_m_per_s: shot.strength.clamp(0.0, 1.0) * MAX_SPEED_M_PER_S,
        }
    }

    /// Whether the ball has stopped.
    pub fn has_stopped(&self) -> bool {
        self.speed_m_per_s <= 0.0
    }
}

/// The ball: rolling, or at rest.
pub struct Ball {
    motion: Option<Motion>,
}

impl Component for Ball {}

impl Ball {
    /// Whether the ball is at rest: it can be shot.
    pub fn is_at_rest(&self) -> bool {
        self.motion.is_none()
    }
}

/// The last shot: where it left from, the shot itself, and where it came to rest, once it has.
#[derive(Clone, Copy)]
struct RecordedShot {
    start: Vec3,
    shot: Shot,
    landing: Option<Vec3>,
}

/// The last shot the ball received, and whether the ball is replaying it.
#[derive(Default)]
pub struct ShotRecord {
    last: Option<RecordedShot>,
    is_replaying: bool,
}

impl Resource for ShotRecord {}

/// Spawns the ball on the tee, drawn with `texture` (a disc), glowing and lighting around it.
pub fn spawn(world: &mut World, texture: Handle<Texture>) {
    world.spawn((
        Position::new(TEE + Vec3::Z * RADIUS_M),
        Ball { motion: None },
        Sprite {
            anchor: Vec2::splat(0.5),
            tint: GLOW,
            emission_nits: GLOW_NITS,
            ..Sprite::new(texture, Vec2::splat(2.0 * RADIUS_M))
        },
        LIGHT,
    ));
}

/// Simulation: applies the player's commands to the ball, then rolls it for the tick.
pub fn simulate(
    time: Res<SimulationTime>,
    world: Res<StaticWorld>,
    commands: Res<InputCommands<BallCommand>>,
    mut record: ResMut<ShotRecord>,
    mut balls: Query<(&mut Ball, &mut Position)>,
) {
    for (ball, position) in balls.iter_mut() {
        for &command in commands.current() {
            apply(command, ball, position, &mut record);
        }
        let Some(motion) = &mut ball.motion else {
            continue;
        };
        roll(
            &world,
            &mut position.current,
            motion,
            time.step_secs(),
            &mut |_| {},
        );
        if has_fallen(position.current) {
            info!("the ball fell off the hole");
            ball.motion = None;
            record.land(position.current);
            if let Some(last) = record.last {
                position.teleport(last.start);
            }
        } else if motion.has_stopped() {
            ball.motion = None;
            record.land(position.current);
        }
    }
}

/// Applies `command` to the ball standing at `position`.
fn apply(command: BallCommand, ball: &mut Ball, position: &mut Position, record: &mut ShotRecord) {
    match command {
        BallCommand::Shoot(shot) if ball.is_at_rest() => {
            info!(
                "shot: direction {:?}, strength {:.2}",
                shot.direction, shot.strength
            );
            record.last = Some(RecordedShot {
                start: position.current,
                shot,
                landing: None,
            });
            record.is_replaying = false;
            ball.motion = Some(Motion::of(shot));
        }
        BallCommand::Shoot(_) => {}
        BallCommand::Replay => {
            let Some(last) = record.last else {
                info!("no shot to replay yet");
                return;
            };
            info!("replaying the last shot from its command");
            position.teleport(last.start);
            record.is_replaying = true;
            ball.motion = Some(Motion::of(last.shot));
        }
        BallCommand::Reset => {
            position.teleport(TEE + Vec3::Z * RADIUS_M);
            ball.motion = None;
        }
    }
}

impl ShotRecord {
    /// The ball came to rest at `at`: records the landing of a shot, or compares a replay's with it.
    fn land(&mut self, at: Vec3) {
        let Some(last) = &mut self.last else {
            return;
        };
        match (self.is_replaying, last.landing) {
            (true, Some(landing)) => {
                let is_same =
                    at.to_array().map(f32::to_bits) == landing.to_array().map(f32::to_bits);
                if is_same {
                    info!("replay came to rest at {at:?}: the same place, bit for bit");
                } else {
                    info!(
                        "replay came to rest at {at:?}, not at {landing:?}: the shot did not replay"
                    );
                }
            }
            _ => {
                info!("the ball came to rest at {at:?}");
                last.landing = Some(at);
            }
        }
        self.is_replaying = false;
    }
}

/// Rolls a ball whose center is at `center` for `step_secs` of `motion`, then slows it down; `on_hit` sees each hit.
/// The simulation rolls the ball with it, and the presentation predicts a shot's path with it: both give the same
/// path.
pub fn roll(
    world: &StaticWorld,
    center: &mut Vec3,
    motion: &mut Motion,
    step_secs: f32,
    on_hit: &mut impl FnMut(&SweepHit),
) {
    let mut left_m = motion.speed_m_per_s * step_secs;
    while left_m > 0.0 {
        let length_m = left_m.min(STEP_M);
        left_m -= length_m;
        step(world, center, motion, length_m, on_hit);
    }
    motion.speed_m_per_s = (motion.speed_m_per_s - DECELERATION_M_PER_S2 * step_secs).max(0.0);
}

/// Moves the ball `length_m` along its heading, pulled down a little, sliding along floors and bouncing off walls.
fn step(
    world: &StaticWorld,
    center: &mut Vec3,
    motion: &mut Motion,
    length_m: f32,
    on_hit: &mut impl FnMut(&SweepHit),
) {
    let mut moved = (motion.heading - Vec3::Z * FALL_PER_M) * length_m;
    for _ in 0..MAX_SLIDES {
        let Some(hit) = world.sweep_sphere(*center, RADIUS_M, moved) else {
            *center += moved;
            return;
        };
        *center += moved * hit.time;
        on_hit(&hit);
        let rest = moved * (1.0 - hit.time);
        if hit.normal.z < WALL_MAX_NORMAL_Z {
            // A wall: the ball bounces off it.
            motion.heading = reflect(motion.heading, hit.normal)
                .with_z(0.0)
                .normalize_or(motion.heading);
            moved = reflect(rest, hit.normal);
        } else {
            // A floor: the ball slides along it.
            moved = rest - hit.normal * rest.dot(hit.normal);
        }
    }
}

/// Whether a ball whose center is at `center` has fallen off the hole.
pub fn has_fallen(center: Vec3) -> bool {
    center.z < FALLEN_M
}

/// `vector` bounced off a surface of unit normal `normal`.
fn reflect(vector: Vec3, normal: Vec3) -> Vec3 {
    vector - normal * (2.0 * vector.dot(normal))
}
