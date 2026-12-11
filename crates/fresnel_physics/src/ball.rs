//! The ball (ADR 0056): a rigid sphere rolling on the static world, the heart of a mini golf's feel.
//!
//! # Determinism
//!
//! The same shot from the same place gives the same path and the same rest point, bit for bit, on every machine
//! of the targets: the ball's motion follows the static world's rules (`docs/architecture/physics.md#determinism-rules`):
//! `f32` addition, subtraction, multiplication, division and square root only, besides operations that do not
//! round; never a standard transcendental function, `mul_add` or an approximate SIMD instruction.

mod rigid;
mod settings;
mod substep;
mod tuning;

use std::mem;

use fresnel_core::math::Vec3;
use fresnel_ecs::Component;

use crate::{StaticWorld, SurfaceId};
use rigid::Velocities;
use substep::Substep;

pub use settings::{BallSettings, BallSettingsProblem};
pub use tuning::BallTuning;

/// A ball: a rigid sphere with a velocity and an angular velocity, which rolls on the static world, a component.
/// Its center is the entity's `Position`, so that it is drawn moving smoothly between ticks.
///
/// [`add_balls`](crate::add_balls) moves every ball at each tick of the simulation, with the game's
/// [`BallTuning`]:
///
/// - **gravity** pulls it down, and along slopes;
/// - **on a surface**, it skids, braked by the surface's sliding friction, which also turns it until its contact
///   point stops: it rolls, at 5/7 of its speed when hit without spin. Rolling, it slows by the surface's rolling
///   resistance. Down a slope, gravity speeds a rolling ball by 5/7 of what it speeds a skidding one;
/// - **moving**, it is swept against the static world at each substep of the tick: stopped at the first surface it
///   hits, it bounces off with the surface's restitution (and its friction, which spins it), or slides along it
///   if it hits it slowly, then moves on for the time left. It never goes through a surface, however fast;
/// - **coming to rest**: slower than [`rest_speed_m_per_s`](BallSettings::rest_speed_m_per_s) for
///   [`rest_secs`](BallSettings::rest_secs), on a surface whose rolling resistance holds it against the slope,
///   it sleeps, its velocities exactly zero, and no longer moves until it is [shot](Self::shoot), or
///   [pushed](Self::add_acceleration) harder than its surface holds it.
///
/// A cup is a hole in the felt: the ball drops in when slow, and runs over it when fast.
///
/// [`advance`](Self::advance) moves a ball without the ECS: tests, and the presentation predicting a shot's path
/// with the simulation's own code.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ball {
    velocities: Velocities,
    /// The pushes of the next tick, in meters per second squared.
    acceleration: Vec3,
    /// How long it has been still, in seconds.
    still_secs: f32,
    is_asleep: bool,
    /// Whether it was shot since its last tick: reported at its next.
    was_shot: bool,
    /// The surface it moved on during its last substep, `None` in the air.
    ground: Option<SurfaceId>,
}

impl Component for Ball {}

/// What happened to a ball during a tick, in order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BallEvent {
    /// It was [shot](Ball::shoot), since the previous tick: the first event of the tick it starts moving.
    Shot,
    /// It bounced off a surface (a landing, a rail): what for a sound.
    Contact {
        /// What it hit.
        surface: SurfaceId,
        /// How fast it moved into the surface, in meters per second: at least the settings'
        /// [`min_bounce_speed_m_per_s`](BallSettings::min_bounce_speed_m_per_s).
        impact_speed_m_per_s: f32,
    },
    /// It came to rest.
    Rest,
}

impl Ball {
    /// A still ball, not at rest yet: placed, it settles where it stands, then comes to rest.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The velocity of its center, in meters per second.
    #[must_use]
    pub fn velocity(&self) -> Vec3 {
        self.velocities.linear
    }

    /// How it turns about its center, in radians per second, about the vector's axis (right-handed).
    #[must_use]
    pub fn angular_velocity(&self) -> Vec3 {
        self.velocities.angular
    }

    /// Whether it is at rest: asleep, its velocities exactly zero.
    #[must_use]
    pub fn is_at_rest(&self) -> bool {
        self.is_asleep
    }

    /// The surface it rolls, slides or rests on, as of its last tick: `None` in the air, and before its first
    /// tick. What a rolling sound plays the sound of.
    #[must_use]
    pub fn ground(&self) -> Option<SurfaceId> {
        self.ground
    }

    /// Shoots it: changes its velocity by `velocity_change`, in meters per second, without spin, as a putter
    /// does. A shot is a command of the player, sent to the simulation, so that it can be replayed.
    pub fn shoot(&mut self, velocity_change: Vec3) {
        self.velocities.linear += velocity_change;
        self.was_shot = true;
        self.wake();
    }

    /// Gives it the velocity `velocity`, in meters per second, without spin: [`Vec3::ZERO`] stops it where it
    /// stands, to settle and come to rest there, as a rule that puts a ball back does after moving it. Unlike a
    /// [shot](Self::shoot), it is not reported.
    pub fn set_velocity(&mut self, velocity: Vec3) {
        self.velocities.linear = velocity;
        self.velocities.angular = Vec3::ZERO;
        self.wake();
    }

    /// Pushes it during the next tick, with `acceleration` in meters per second squared, added to gravity and to
    /// the other pushes of the tick: a force per unit of mass (a cup's pull, the wind, a booster). Added again at
    /// each tick for a lasting force. A ball at rest wakes if the push is more than its surface holds.
    pub fn add_acceleration(&mut self, acceleration: Vec3) {
        self.acceleration += acceleration;
    }

    /// Moves a ball whose center is at `center` for one tick of `step_secs` seconds, on `world`, with `tuning`;
    /// `on_event` sees what happens to it, in order. A ball whose tuning is not ready waits where it is.
    pub fn advance(
        &mut self,
        center: &mut Vec3,
        world: &StaticWorld,
        tuning: &BallTuning,
        step_secs: f32,
        on_event: &mut impl FnMut(BallEvent),
    ) {
        let pushes = mem::take(&mut self.acceleration);
        let Some(settings) = tuning.settings().filter(|_| tuning.is_ready()) else {
            return;
        };
        if mem::take(&mut self.was_shot) {
            on_event(BallEvent::Shot);
        }
        // Lossless: a few substeps.
        let substeps = settings.substeps.get() as f32;
        let substep = Substep {
            world,
            tuning,
            settings,
            acceleration: Vec3::new(0.0, 0.0, -settings.gravity_m_per_s2) + pushes,
            secs: step_secs / substeps,
        };
        if self.is_asleep {
            if pushes == Vec3::ZERO
                || substep
                    .support(*center, Vec3::ZERO)
                    .is_some_and(|support| substep.holds(&support))
            {
                return;
            }
            self.wake();
        }
        for _ in 0..settings.substeps.get() {
            let footing = substep.run(center, &mut self.velocities, on_event);
            self.ground = footing.ground;
            if footing.is_held && self.velocities.linear.length() < settings.rest_speed_m_per_s {
                self.still_secs += substep.secs;
            } else {
                self.still_secs = 0.0;
            }
            if self.still_secs >= settings.rest_secs {
                *self = Self {
                    is_asleep: true,
                    ground: self.ground,
                    ..Self::default()
                };
                on_event(BallEvent::Rest);
                return;
            }
        }
    }

    /// Wakes it: it moves again, and must be still for a while before it comes to rest again.
    fn wake(&mut self) {
        self.is_asleep = false;
        self.still_secs = 0.0;
    }
}
