//! The demo's ball (simulation): the engine's ball (`fresnel_physics::Ball`, docs/architecture/physics.md#the-ball),
//! glowing. It receives the player's shots as commands, and records the last shot so that it can be replayed from
//! its command, coming to rest at the same place, bit for bit.

use fresnel_app::{InputCommands, Position};
use fresnel_assets::Handle;
use fresnel_core::info;
use fresnel_core::math::{Vec2, Vec3};
use fresnel_ecs::{Component, Entity, Query, Res, ResMut, Resource, With, World};
use fresnel_physics::{Ball, BallEvent, BallEvents, BallTuning};
use fresnel_render::{Color, PointLight, Sprite, Texture};
use fresnel_script::Tags;

/// Above the middle of the tee mat of the hole's start piece, at the origin: where the ball is put, to drop onto the
/// mat and come to rest there.
const TEE: Vec3 = Vec3::new(0.0, -0.2, 0.15);
/// Speed of the strongest shot, in meters per second: harder than a real putt, so that it feels strong. From the tee,
/// it flies off the kicker and bounces off the turn's far rail; even faster, nothing leaves the hole.
const MAX_SPEED_M_PER_S: f32 = 5.0;
/// The ball's tag, which the demo's scripts find it by.
const BALL_TAG: &str = "ball";
/// Height under which the ball has fallen off the hole, in meters.
const FALLEN_M: f32 = -1.0;

/// The ball's glow: warm white, bright enough to bloom against the dusk.
const GLOW: Color = Color::new(1.0, 0.92, 0.8);
/// How bright the ball glows, in candelas per square meter.
const GLOW_NITS: f32 = 30.0;
/// The ball's light: a candle's worth of warm light around it, as in the game, where it lights the course; the rails
/// and the post cast its shadows, through their shadow meshes (ADR 0061).
const LIGHT: PointLight = PointLight::new(Color::new(1.0, 0.85, 0.65), 15.0, 1.5).with_shadows();

/// The ball the player shoots, a component: the rain's balls (`rain.luau`) roll on their own.
pub struct PlayerBall;

impl Component for PlayerBall {}

/// A shot: where the ball goes on the ground and how hard it is hit. What the input schedule sends, and what a replay
/// sends again.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    /// The direction on the ground, of length 1.
    pub direction: Vec2,
    /// From 0, a touch, to 1, the strongest shot.
    pub strength: f32,
}

impl Shot {
    /// The change of velocity the shot gives the ball, in meters per second.
    pub fn velocity(self) -> Vec3 {
        self.direction.normalize_or_zero().extend(0.0)
            * (self.strength.clamp(0.0, 1.0) * MAX_SPEED_M_PER_S)
    }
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

/// The last shot: where it left from, the shot itself, and where it came to rest, once it has.
#[derive(Clone, Copy)]
struct RecordedShot {
    start: Vec3,
    shot: Shot,
    landing: Option<Vec3>,
}

/// The last shot the ball received, whether the ball is rolling from it, and whether it is replaying it.
#[derive(Default)]
pub struct ShotRecord {
    last: Option<RecordedShot>,
    is_rolling: bool,
    is_replaying: bool,
}

impl Resource for ShotRecord {}

/// Spawns the ball above the tee, drawn with `texture` (a disc), glowing and lighting around it: it drops onto the
/// mat.
pub fn spawn(world: &mut World, texture: Handle<Texture>) {
    world.spawn((
        Position::new(TEE),
        Ball::new(),
        PlayerBall,
        Sprite {
            anchor: Vec2::splat(0.5),
            tint: GLOW,
            emission_nits: GLOW_NITS,
            // Sized to the ball by `size_sprites` once its settings are loaded.
            ..Sprite::new(texture, Vec2::ZERO)
        },
        LIGHT,
        // How the demo's scripts find it.
        Tags(vec![BALL_TAG.to_owned()]),
    ));
}

/// Simulation, after the engine moved the ball: records where its shot came to rest, puts it back where its shot
/// left from if it fell off the hole, then applies the player's commands, which move it from the next tick.
pub fn simulate(
    events: Res<BallEvents>,
    commands: Res<InputCommands<BallCommand>>,
    mut record: ResMut<ShotRecord>,
    mut balls: Query<(Entity, &mut Ball, &mut Position), With<PlayerBall>>,
) {
    for (entity, ball, position) in balls.iter_mut() {
        if events
            .current()
            .any(|&event| event == (entity, BallEvent::Rest))
        {
            record.land(position.current);
        }
        if has_fallen(position.current) {
            info!("the ball fell off the hole");
            record.land(position.current);
            let start = record.last.map_or(TEE, |last| last.start);
            position.teleport(start);
            *ball = Ball::new();
        }
        for &command in commands.current() {
            apply(command, ball, position, &mut record);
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
            record.is_rolling = true;
            record.is_replaying = false;
            ball.shoot(shot.velocity());
        }
        BallCommand::Shoot(_) => {}
        BallCommand::Replay => {
            let Some(last) = record.last else {
                info!("no shot to replay yet");
                return;
            };
            info!("replaying the last shot from its command");
            position.teleport(last.start);
            *ball = Ball::new();
            ball.shoot(last.shot.velocity());
            record.is_rolling = true;
            record.is_replaying = true;
        }
        BallCommand::Reset => {
            position.teleport(TEE);
            *ball = Ball::new();
            record.is_rolling = false;
        }
    }
}

impl ShotRecord {
    /// The ball came to rest at `at`, or fell off the hole there: records the landing of a shot, or compares a
    /// replay's with it.
    fn land(&mut self, at: Vec3) {
        let Some(last) = self.last.as_mut().filter(|_| self.is_rolling) else {
            return;
        };
        self.is_rolling = false;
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

/// Whether a ball whose center is at `center` has fallen off the hole.
pub fn has_fallen(center: Vec3) -> bool {
    center.z < FALLEN_M
}

/// Presentation: draws each ball as large as its settings make it, which hot reload may change.
pub fn size_sprites(tuning: Res<BallTuning>, mut balls: Query<(&Ball, &mut Sprite)>) {
    let Some(settings) = tuning.settings() else {
        return;
    };
    for (_, sprite) in balls.iter_mut() {
        sprite.size = Vec2::splat(2.0 * settings.radius_m);
    }
}
