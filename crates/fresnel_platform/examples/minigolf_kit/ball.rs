//! The player's ball (simulation): the engine's ball (`fresnel_physics::Ball`, docs/architecture/physics.md#the-ball),
//! glowing, shot by the player's aim (`aim.rs`) through commands. Shared by the mini golf demos.

use fresnel_app::{InputCommands, Position};
use fresnel_assets::Handle;
use fresnel_core::info;
use fresnel_core::math::{Vec2, Vec3};
use fresnel_ecs::{Component, Query, Res, With, World};
use fresnel_physics::{Ball, BallTuning};
use fresnel_render::{Color, PointLight, ShowsThrough, Sprite, Texture};
use fresnel_script::Tags;

/// Above the middle of the tee mat of the test kit's start piece, at the origin: where the ball is put, to drop onto
/// the mat and come to rest there.
pub const TEE: Vec3 = Vec3::new(0.0, -0.2, 0.15);
/// Speed of the strongest shot, in meters per second: harder than a real putt, so that it feels strong. From the tee,
/// it flies off the kicker and bounces off the turn's far rail; even faster, nothing leaves the hole.
const MAX_SPEED_M_PER_S: f32 = 5.0;
/// The ball's tag, which the demos' scripts find it by.
const BALL_TAG: &str = "ball";

/// The ball's glow: warm white, bright enough to bloom against the dark.
const GLOW: Color = Color::new(1.0, 0.92, 0.8);
/// How bright the ball glows, in candelas per square meter.
const GLOW_NITS: f32 = 30.0;
/// The ball's light: a candle's worth of warm light around it, as in the game, where it lights the course; the rails
/// and the post cast its shadows, through their shadow meshes (ADR 0061).
const LIGHT: PointLight = PointLight::new(Color::new(1.0, 0.85, 0.65), 15.0, 1.5).with_shadows();
/// Pixels across the disc the ball and the aim's beads are drawn with.
const DISC_PX: u32 = 32;

/// The ball the player shoots, a component: the kit demo's rain of balls (`rain.luau`) roll on their own.
pub struct PlayerBall;

impl Component for PlayerBall {}

/// A shot: where the ball goes on the ground and how hard it is hit. What the input schedule sends to the simulation,
/// as a command.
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

/// Spawns the player's ball above the tee, drawn with `texture` (a [`disc`]), glowing and lighting around it, showing
/// through what hides it (a tree, a lantern post, a rail) in its glow's color: it drops onto the mat.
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
        ShowsThrough::new(GLOW),
        // How the demos' scripts find it.
        Tags(vec![BALL_TAG.to_owned()]),
    ));
}

/// Simulation: shoots the player's ball with the player's shots, if it is at rest; it moves from the next tick.
pub fn shoot(shots: Res<InputCommands<Shot>>, mut balls: Query<&mut Ball, With<PlayerBall>>) {
    for ball in balls.iter_mut() {
        for &shot in shots.current() {
            if ball.is_at_rest() {
                info!(
                    "shot: direction {:?}, strength {:.2}",
                    shot.direction, shot.strength
                );
                ball.shoot(shot.velocity());
            }
        }
    }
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

/// The disc the ball and the aim's beads are drawn with: white, opaque inside its circle, transparent outside, which
/// the sprites leave undrawn.
pub fn disc() -> Result<Texture, fresnel_render::Error> {
    let radius = DISC_PX as f32 / 2.0;
    Texture::from_fn(DISC_PX, DISC_PX, |x, y| {
        // Lossless: pixels of a small texture. Each pixel is sampled at its center.
        let offset = Vec2::new(x as f32, y as f32) + 0.5 - radius;
        let alpha = if offset.length() <= radius {
            u8::MAX
        } else {
            0
        };
        [u8::MAX, u8::MAX, u8::MAX, alpha]
    })
}
