//! One substep of a ball's motion: gravity and pushes, the friction and rolling resistance of the surface it
//! rests on, then the move, swept against the static world, bouncing or sliding at each hit.

use fresnel_assets::SurfaceValues;
use fresnel_core::math::Vec3;

use super::rigid::Velocities;
use crate::{BallEvent, BallSettings, BallTuning, StaticWorld, SurfaceId, SweepHit};

/// How far from the ball a surface still holds it, in meters: a ball resting or rolling on the felt stays this
/// close to it, at most, between substeps.
const SUPPORT_GAP_M: f32 = 0.000_5;
/// Most hits a substep's move responds to: a corner holds the ball between two rails and the felt. Past them, the
/// rest of the move is dropped: the ball never goes through a surface.
const MAX_HITS: usize = 4;

/// What a substep rolls a ball with.
pub(super) struct Substep<'a> {
    pub(super) world: &'a StaticWorld,
    pub(super) tuning: &'a BallTuning,
    pub(super) settings: &'a BallSettings,
    /// Gravity and the pushes of the tick, in meters per second squared.
    pub(super) acceleration: Vec3,
    /// Its duration, in seconds.
    pub(super) secs: f32,
}

/// The surface a ball rests or rolls on.
#[derive(Clone, Copy, Debug)]
pub(super) struct Support {
    /// Unit normal of the contact, from the surface towards the ball.
    normal: Vec3,
    /// What the surface is made of.
    surface: SurfaceId,
    /// How hard the ball presses on it, per unit of mass, in meters per second squared: the part of the
    /// acceleration into it.
    press: f32,
}

/// Where a substep leaves a ball.
#[derive(Clone, Copy, Debug)]
pub(super) struct Footing {
    /// The surface it rolled, slid or rested on; `None` in the air.
    pub(super) ground: Option<SurfaceId>,
    /// Whether its surface holds it, rolling: it may come to rest there.
    pub(super) is_held: bool,
}

impl Substep<'_> {
    /// The surface a ball centered on `center`, moving at `velocity`, rests or rolls on: of all those it touches
    /// or nearly, not leaving them faster than a bounce, the one it presses hardest on.
    pub(super) fn support(&self, center: Vec3, velocity: Vec3) -> Option<Support> {
        let mut support: Option<Support> = None;
        let reach = self.settings.radius_m + SUPPORT_GAP_M;
        self.world.for_each_contact(center, reach, |contact| {
            let press = -self.acceleration.dot(contact.normal);
            let is_leaving = velocity.dot(contact.normal) >= self.settings.min_bounce_speed_m_per_s;
            if press > 0.0 && !is_leaving && support.is_none_or(|best| press > best.press) {
                support = Some(Support {
                    normal: contact.normal,
                    surface: contact.surface,
                    press,
                });
            }
        });
        support
    }

    /// Whether `support` holds a still ball: its rolling resistance is at least the pull of the acceleration
    /// along it, both forces at the ball's center.
    pub(super) fn holds(&self, support: &Support) -> bool {
        let Some(values) = self.tuning.surface(support.surface) else {
            return false;
        };
        let pull = self.acceleration - support.normal * self.acceleration.dot(support.normal);
        pull.length() <= values.rolling_resistance * support.press
    }

    /// Moves a ball centered on `center` for the substep, reporting its bounces to `on_event`. Returns the surface
    /// it moved on, and whether that surface holds it.
    pub(super) fn run(
        &self,
        center: &mut Vec3,
        velocities: &mut Velocities,
        on_event: &mut impl FnMut(BallEvent),
    ) -> Footing {
        let support = self.support(*center, velocities.linear);
        velocities.linear += self.acceleration * self.secs;
        let is_held = support.is_some_and(|support| self.roll(velocities, &support));
        self.travel(center, velocities, on_event);
        Footing {
            ground: support.map(|support| support.surface),
            is_held,
        }
    }

    /// Rolls the ball on its support: its friction and rolling resistance work on it. Its move then meets the
    /// support, if gravity presses it on it, and slides along it. Returns whether the support holds it, rolling.
    fn roll(&self, velocities: &mut Velocities, support: &Support) -> bool {
        let Some(values) = self.tuning.surface(support.surface) else {
            return false;
        };
        let normal = support.normal;
        let radius_m = self.settings.radius_m;
        let press_impulse = support.press * self.secs;
        let rolls = velocities.rub(normal, radius_m, values.sliding_friction * press_impulse);
        if rolls {
            velocities.resist(normal, radius_m, values.rolling_resistance * press_impulse);
        }
        rolls && self.holds(support)
    }

    /// Moves the ball along its velocity for the substep, sweeping it against the world: stopped at the first
    /// hit, it responds, then moves on for the time left, a few hits at most.
    fn travel(
        &self,
        center: &mut Vec3,
        velocities: &mut Velocities,
        on_event: &mut impl FnMut(BallEvent),
    ) {
        let mut secs_left = self.secs;
        for _ in 0..MAX_HITS {
            if velocities.linear == Vec3::ZERO {
                return;
            }
            let motion = velocities.linear * secs_left;
            let Some(hit) = self
                .world
                .sweep_sphere(*center, self.settings.radius_m, motion)
            else {
                *center += motion;
                return;
            };
            *center += motion * hit.time;
            secs_left -= secs_left * hit.time;
            self.respond(&hit, velocities, on_event);
        }
    }

    /// Responds to `hit`: the ball bounces off what it hit, if it moves into it fast enough, or slides along it.
    ///
    /// The speed the acceleration gave the ball into the surface during the substep does not count towards a
    /// bounce: a ball resting on the felt gains that much at each substep, and must not hop, whatever the number
    /// of substeps.
    fn respond(
        &self,
        hit: &SweepHit,
        velocities: &mut Velocities,
        on_event: &mut impl FnMut(BallEvent),
    ) {
        let speed = -velocities.linear.dot(hit.normal);
        let gained = (-self.acceleration.dot(hit.normal)).max(0.0) * self.secs;
        if speed - gained < self.settings.min_bounce_speed_m_per_s {
            velocities.stop_into(hit.normal);
            return;
        }
        let Some(SurfaceValues {
            sliding_friction,
            restitution,
            ..
        }) = self.tuning.surface(hit.surface)
        else {
            velocities.stop_into(hit.normal);
            return;
        };
        let impulse = velocities.bounce(hit.normal, speed, restitution);
        velocities.rub(
            hit.normal,
            self.settings.radius_m,
            sliding_friction * impulse,
        );
        on_event(BallEvent::Contact {
            surface: hit.surface,
            impact_speed_m_per_s: speed,
        });
    }
}
