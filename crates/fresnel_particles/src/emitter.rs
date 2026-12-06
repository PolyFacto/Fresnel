//! The emitter: the component that emits particles, moves them, and lists them for the renderer.

use std::time::Duration;

use fresnel_assets::{Handle, Image};
use fresnel_ecs::{Component, SerialiseMode};
use fresnel_jobs::JobSystem;
use fresnel_math::{IsoProjection, Vec3, WorldPos};
use fresnel_render::{Blend, Particle, ParticleGroup, Region};
use serde::{Deserialize, Serialize, Serializer};

use crate::live::{Live, Look, Motion, Spawn};
use crate::random::Random;

/// The particles a new emitter emits per second.
const DEFAULT_RATE_PER_S: f32 = 10.0;
/// The most particles a new emitter keeps alive at once.
const DEFAULT_MAX_PARTICLES: u32 = 1_000;
/// The shortest and the longest a particle of a new emitter lives, in seconds.
const DEFAULT_LIFETIME_S: (f32, f32) = (1.0, 1.0);
/// The velocity of the particles of a new emitter, in world units per second: rising slowly.
const DEFAULT_VELOCITY: Vec3 = Vec3::new(0.0, 0.0, 1.0);
/// The size of the particles of a new emitter, at birth and at death, in reference pixels.
const DEFAULT_SIZE_PX: (f32, f32) = (32.0, 32.0);
/// The colour of the particles of a new emitter, at birth and at death: their image, unchanged.
const DEFAULT_COLOR: ([f32; 4], [f32; 4]) = ([1.0; 4], [1.0; 4]);

/// Emits particles from a world position, moves them, and lists them for the renderer.
///
/// Each frame, [`simulate_particles`](crate::simulate_particles) ages the particles of each
/// emitter, removes those whose life is over, moves and turns the others, emits new ones at
/// [`rate`](Self::rate) and for the [`burst`](Self::burst)s asked for, then writes them to the
/// [`Particles`](fresnel_render::Particles) the renderer draws: one group per emitter, with its
/// image, its region and its blend.
///
/// The particles live in world space: once born, they no longer follow the emitter, so that a
/// moving emitter leaves a trail. Each one draws its random values, where it is born, its
/// lifetime, its velocity, its rotation and its spin, between the bounds of the settings. Its
/// size and its colour go from their value at birth to their value at death, in proportion to its
/// age.
///
/// The settings are its public fields, set by `Emitter::new` and the `with_` methods, and
/// changed by the game at any time: they apply to the particles born from then on, except the
/// image, the region, the acceleration, the drag, the look and the blend, which apply to every
/// particle.
///
/// Like the sprite, the emitter is part of the presentation: snapshots leave it out.
///
/// # In the formats
///
/// The formats of the ECS hold it under the name `emitter`: its settings, the image as the path
/// of its file (see [`Assets::writing`](fresnel_assets::Assets::writing)), and not its particles.
/// In a scene, only the image is needed: the other settings left out take the values
/// [`Emitter::new`] gives them. An emitter read starts without particles.
///
/// ```ron
/// "emitter": (
///     image: "particles/spark.png",
///     blend: Additive,
///     rate: 40.0,
///     lifetime: (0.4, 0.8),
///     velocity: (0.0, 0.0, 3.0),
///     velocity_spread: (2.0, 2.0, 1.0),
///     acceleration: (0.0, 0.0, -9.8),
///     size: (24.0, 4.0),
///     color: ((4.0, 2.0, 0.6, 1.0), (2.0, 0.4, 0.1, 0.0)),
/// ),
/// ```
///
/// # Values out of range
///
/// Reading a value out of its range from the formats fails, with an error that names it: a
/// number that is not finite, a negative rate, spawn radius, drag, size or colour, or a lifetime
/// that is not greater than zero or whose first bound is greater than its second (an endless
/// lifetime, `inf`, is valid). Set by the game, such a value is read by the simulation as the
/// nearest harmless one: a rate, a spawn radius or a drag that is not valid as zero, a vector, a
/// rotation or a spin that is not finite as zero, a size or a channel of colour that is not valid
/// as zero; an emitter whose lifetime is not greater than zero, or whose position is not finite,
/// emits nothing.
#[derive(Clone, Debug, Deserialize)]
#[serde(try_from = "EmitterData")]
pub struct Emitter {
    /// The image each particle draws.
    pub image: Handle<Image>,
    /// The part of the image drawn: `None`, by default, the whole image; or `Some(Region)`, a
    /// rectangle of it.
    pub region: Option<Region>,
    /// How the particles are blended over what is behind them: [`Blend::Alpha`], by default, such
    /// as smoke, sorted from the back to the front; or [`Blend::Additive`], such as sparks, which
    /// need no sorting.
    pub blend: Blend,
    /// How many particles are emitted per second, `10.0` by default. A fraction of a particle is
    /// carried over to the next frame, so that `0.5` emits one particle every 2 seconds.
    pub rate: f32,
    /// The most particles alive at once, `1000` by default: what would be emitted beyond it, by
    /// the rate or a burst, is dropped.
    pub max_particles: u32,
    /// The world position the particles are born around, the origin of the world by default.
    /// The game copies the `Position` of the entity into it each frame.
    pub position: WorldPos,
    /// How far from [`position`](Self::position) the particles are born, in world units: at a
    /// random point of the ball of this radius, every point as likely. `0.0`, by default, at the
    /// position.
    pub spawn_radius: f32,
    /// The shortest and the longest a particle lives, in seconds: each one lives a random time
    /// between them. `(1.0, 1.0)` by default.
    pub lifetime: (f32, f32),
    /// The velocity of a particle at birth, in world units per second: `(0.0, 0.0, 1.0)`, rising,
    /// by default.
    pub velocity: Vec3,
    /// How much the velocity at birth varies, up or down, along each axis: each particle adds to
    /// [`velocity`](Self::velocity) a random value between `-spread` and `+spread` on each axis.
    /// Zero by default.
    pub velocity_spread: Vec3,
    /// The acceleration of every particle, in world units per second squared, such as gravity,
    /// `(0.0, 0.0, -9.8)`, or a wind. Zero by default.
    pub acceleration: Vec3,
    /// How fast the air slows the particles, per second: their velocity loses this fraction of
    /// itself per second, whatever the frame rate, so that `1.0` keeps `e^-1`, about 37%, of it
    /// after a second. Under an acceleration, the particles tend to the speed `acceleration /
    /// drag`, such as smoke rising at a steady speed. Zero by default.
    pub drag: f32,
    /// The range of the rotation of a particle at birth, in radians, clockwise on the screen:
    /// each particle draws a value between the two. `(0.0, 0.0)` by default.
    pub rotation: (f32, f32),
    /// The range of the speed of rotation of a particle, in radians per second, clockwise on the
    /// screen: each particle draws a value between the two. `(0.0, 0.0)` by default.
    pub spin: (f32, f32),
    /// The size of the larger side of the image of a particle, at its birth and at its death, in
    /// reference pixels. `(32.0, 32.0)` by default.
    pub size: (f32, f32),
    /// The colour the image of a particle is multiplied by, at its birth and at its death, in
    /// linear values, followed by the opacity. The colour can go above `1.0`, for particles
    /// brighter than their image, such as sparks; the opacity going to `0.0` fades them out.
    /// White and opaque by default, the image unchanged.
    pub color: ([f32; 4], [f32; 4]),
    /// The particles asked for by [`burst`](Self::burst) since the last simulation.
    burst: u32,
    /// The fraction of a particle the rate emitted, not emitted yet.
    carry: f64,
    /// The generator of the random values of the particles.
    random: Random,
    /// The live particles.
    live: Live,
}

impl Component for Emitter {
    const SERIALISE: SerialiseMode<Self> = SerialiseMode::serde("emitter");
}

impl Emitter {
    /// An emitter of particles of the whole `image`, blended by their opacity, at the origin of
    /// the world: 10 per second, up to 1000, living 1 second, rising at 1 world unit per second,
    /// 32 reference pixels large, of the colour of their image.
    ///
    /// Its random values differ from those of every other emitter.
    #[must_use]
    pub fn new(image: Handle<Image>) -> Self {
        Self {
            image,
            region: None,
            blend: Blend::Alpha,
            rate: DEFAULT_RATE_PER_S,
            max_particles: DEFAULT_MAX_PARTICLES,
            position: WorldPos::ZERO,
            spawn_radius: 0.0,
            lifetime: DEFAULT_LIFETIME_S,
            velocity: DEFAULT_VELOCITY,
            velocity_spread: Vec3::ZERO,
            acceleration: Vec3::ZERO,
            drag: 0.0,
            rotation: (0.0, 0.0),
            spin: (0.0, 0.0),
            size: DEFAULT_SIZE_PX,
            color: DEFAULT_COLOR,
            burst: 0,
            carry: 0.0,
            random: Random::unique(),
            live: Live::default(),
        }
    }

    /// The same emitter, drawing only the `region` of its image.
    #[must_use]
    pub fn with_region(self, region: Region) -> Self {
        Self {
            region: Some(region),
            ..self
        }
    }

    /// The same emitter, blending its particles as `blend` says.
    #[must_use]
    pub fn with_blend(self, blend: Blend) -> Self {
        Self { blend, ..self }
    }

    /// The same emitter, emitting `rate` particles per second.
    #[must_use]
    pub fn with_rate(self, rate: f32) -> Self {
        Self { rate, ..self }
    }

    /// The same emitter, keeping at most `max_particles` alive at once.
    #[must_use]
    pub fn with_max_particles(self, max_particles: u32) -> Self {
        Self {
            max_particles,
            ..self
        }
    }

    /// The same emitter, emitting around `position`.
    #[must_use]
    pub fn with_position(self, position: WorldPos) -> Self {
        Self { position, ..self }
    }

    /// The same emitter, emitting within `spawn_radius` world units of its position.
    #[must_use]
    pub fn with_spawn_radius(self, spawn_radius: f32) -> Self {
        Self {
            spawn_radius,
            ..self
        }
    }

    /// The same emitter, its particles living between `min` and `max` seconds.
    #[must_use]
    pub fn with_lifetime(self, min: f32, max: f32) -> Self {
        Self {
            lifetime: (min, max),
            ..self
        }
    }

    /// The same emitter, its particles born at `velocity`, plus or minus `spread` along each axis,
    /// in world units per second.
    #[must_use]
    pub fn with_velocity(self, velocity: Vec3, spread: Vec3) -> Self {
        Self {
            velocity,
            velocity_spread: spread,
            ..self
        }
    }

    /// The same emitter, its particles accelerated by `acceleration`, in world units per second
    /// squared.
    #[must_use]
    pub fn with_acceleration(self, acceleration: Vec3) -> Self {
        Self {
            acceleration,
            ..self
        }
    }

    /// The same emitter, its particles slowed by `drag` per second.
    #[must_use]
    pub fn with_drag(self, drag: f32) -> Self {
        Self { drag, ..self }
    }

    /// The same emitter, its particles born turned between `min` and `max` radians.
    #[must_use]
    pub fn with_rotation(self, min: f32, max: f32) -> Self {
        Self {
            rotation: (min, max),
            ..self
        }
    }

    /// The same emitter, its particles turning between `min` and `max` radians per second.
    #[must_use]
    pub fn with_spin(self, min: f32, max: f32) -> Self {
        Self {
            spin: (min, max),
            ..self
        }
    }

    /// The same emitter, its particles `start` reference pixels large at birth and `end` at death.
    #[must_use]
    pub fn with_size(self, start: f32, end: f32) -> Self {
        Self {
            size: (start, end),
            ..self
        }
    }

    /// The same emitter, its particles of the colour and opacity `start` at birth and `end` at
    /// death.
    #[must_use]
    pub fn with_color(self, start: [f32; 4], end: [f32; 4]) -> Self {
        Self {
            color: (start, end),
            ..self
        }
    }

    /// The same emitter, drawing its random values from `seed`: two emitters of the same settings
    /// and seed emit the same particles, such as in a test or a replay.
    #[must_use]
    pub fn with_seed(self, seed: u64) -> Self {
        Self {
            random: Random::new(seed),
            ..self
        }
    }

    /// Emits `count` particles at the next simulation, on top of those of the rate, such as the
    /// sparks of a hit. Bursts asked for before the same simulation add up. The particles beyond
    /// [`max_particles`](Self::max_particles) are dropped.
    pub fn burst(&mut self, count: u32) {
        self.burst = self.burst.saturating_add(count);
    }

    /// The number of live particles, as of the last simulation.
    #[must_use]
    pub fn len(&self) -> usize {
        self.live.len()
    }

    /// Whether the emitter has no live particle, as of the last simulation.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The number of particles the emitter holds memory for: it grows to the most particles the
    /// emitter held at once, and is then reused.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.live.capacity()
    }

    /// The particles the next simulation starts from: those alive and those of the bursts asked
    /// for, a measure of its work.
    pub(crate) fn pending(&self) -> usize {
        self.len().saturating_add(self.burst as usize)
    }

    /// Ages, moves and removes the particles by `delta`, then emits the new ones, on `jobs` when
    /// there are enough of them.
    pub(crate) fn update(&mut self, delta: Duration, jobs: &JobSystem) {
        fresnel_profile::zone!("update emitter");
        let seconds = delta.as_secs_f64();
        let motion = Motion::new(
            finite_or_zero_vec(self.acceleration),
            valid_or_zero(self.drag),
            seconds,
        );
        self.live.advance(motion, jobs);
        let count = self.due(seconds);
        if count > 0
            && let Some(spawn) = self.spawn()
        {
            self.live.emit(count, &spawn, &mut self.random);
        }
    }

    /// The number of particles to emit after `seconds`: those of the rate, with the fraction
    /// carried over from the frames before, and of the bursts, within the room left.
    fn due(&mut self, seconds: f64) -> usize {
        self.carry += f64::from(valid_or_zero(self.rate)) * seconds;
        let whole = self.carry.floor();
        self.carry -= whole;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a whole number of zero or more, saturated by the cast if it is too large"
        )]
        let from_rate = whole as u64;
        let due = from_rate.saturating_add(u64::from(std::mem::take(&mut self.burst)));
        let room = (self.max_particles as usize).saturating_sub(self.len());
        usize::try_from(due).unwrap_or(usize::MAX).min(room)
    }

    /// How the particles are born, with the values out of range replaced, or `None` if no
    /// particle can be born.
    fn spawn(&self) -> Option<Spawn> {
        let (first, second) = self.lifetime;
        let lifetime = (first.min(second), first.max(second));
        let lives = !first.is_nan() && !second.is_nan() && lifetime.0 > 0.0;
        let position = self.position.0;
        (lives && position.is_finite()).then(|| Spawn {
            position,
            radius: valid_or_zero(self.spawn_radius),
            lifetime,
            velocity: finite_or_zero_vec(self.velocity),
            spread: finite_or_zero_vec(self.velocity_spread),
            rotation: (
                finite_or_zero(self.rotation.0),
                finite_or_zero(self.rotation.1),
            ),
            spin: (finite_or_zero(self.spin.0), finite_or_zero(self.spin.1)),
        })
    }

    /// The group of the particles, for the renderer.
    pub(crate) fn group(&self) -> ParticleGroup {
        ParticleGroup {
            image: self.image,
            region: self.region,
            blend: self.blend,
            position: self.position,
        }
    }

    /// Writes the particles to `out`, which holds as many: from the back to the front by the
    /// depth of `projection` when they are blended by their opacity. Runs on `jobs` when there are
    /// enough particles.
    pub(crate) fn write(
        &mut self,
        out: &mut [Particle],
        projection: &IsoProjection,
        jobs: &JobSystem,
    ) {
        fresnel_profile::zone!("write particles");
        let look = Look::new(
            (valid_or_zero(self.size.0), valid_or_zero(self.size.1)),
            (
                self.color.0.map(valid_or_zero),
                self.color.1.map(valid_or_zero),
            ),
        );
        let sorted = match self.blend {
            Blend::Alpha => Some(projection),
            Blend::Additive => None,
        };
        self.live.write(out, &look, sorted, jobs);
    }
}

/// `value`, or zero if it is not finite.
fn finite_or_zero(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}

/// `value`, or zero if it is not finite.
fn finite_or_zero_vec(value: Vec3) -> Vec3 {
    if value.is_finite() { value } else { Vec3::ZERO }
}

/// `value`, or zero if it is not finite or is negative.
fn valid_or_zero(value: f32) -> f32 {
    if value.is_finite() && value >= 0.0 {
        value
    } else {
        0.0
    }
}

/// What the formats of the ECS hold of an [`Emitter`]: its settings, and not its particles.
#[derive(Serialize, Deserialize)]
#[serde(rename = "Emitter")]
struct EmitterData {
    image: Handle<Image>,
    #[serde(default)]
    region: Option<Region>,
    #[serde(default)]
    blend: Blend,
    #[serde(default = "default_rate")]
    rate: f32,
    #[serde(default = "default_max_particles")]
    max_particles: u32,
    #[serde(default)]
    position: WorldPos,
    #[serde(default)]
    spawn_radius: f32,
    #[serde(default = "default_lifetime")]
    lifetime: (f32, f32),
    #[serde(default = "default_velocity")]
    velocity: Vec3,
    #[serde(default)]
    velocity_spread: Vec3,
    #[serde(default)]
    acceleration: Vec3,
    #[serde(default)]
    drag: f32,
    #[serde(default)]
    rotation: (f32, f32),
    #[serde(default)]
    spin: (f32, f32),
    #[serde(default = "default_size")]
    size: (f32, f32),
    #[serde(default = "default_color")]
    color: ([f32; 4], [f32; 4]),
}

fn default_rate() -> f32 {
    DEFAULT_RATE_PER_S
}

fn default_max_particles() -> u32 {
    DEFAULT_MAX_PARTICLES
}

fn default_lifetime() -> (f32, f32) {
    DEFAULT_LIFETIME_S
}

fn default_velocity() -> Vec3 {
    DEFAULT_VELOCITY
}

fn default_size() -> (f32, f32) {
    DEFAULT_SIZE_PX
}

fn default_color() -> ([f32; 4], [f32; 4]) {
    DEFAULT_COLOR
}

impl EmitterData {
    /// Why the settings are out of range, if they are.
    fn check(&self) -> Result<(), &'static str> {
        let not_negative = |value: f32| value.is_finite() && value >= 0.0;
        let finite_pair = |(first, second): (f32, f32)| first.is_finite() && second.is_finite();
        let checks = [
            (
                not_negative(self.rate),
                "the rate of an emitter must be a finite number of zero or more",
            ),
            (
                self.position.0.is_finite(),
                "the position of an emitter must be finite",
            ),
            (
                not_negative(self.spawn_radius),
                "the spawn radius of an emitter must be a finite number of zero or more",
            ),
            (
                self.lifetime.0 > 0.0 && self.lifetime.0 <= self.lifetime.1,
                "the lifetime of an emitter must be two numbers of seconds greater than zero, the \
                 first no greater than the second",
            ),
            (
                self.velocity.is_finite()
                    && self.velocity_spread.is_finite()
                    && self.acceleration.is_finite(),
                "the velocity, the velocity spread and the acceleration of an emitter must be finite",
            ),
            (
                not_negative(self.drag),
                "the drag of an emitter must be a finite number of zero or more",
            ),
            (
                finite_pair(self.rotation) && finite_pair(self.spin),
                "the rotation and the spin of an emitter must be finite",
            ),
            (
                not_negative(self.size.0) && not_negative(self.size.1),
                "the sizes of an emitter must be finite numbers of zero or more",
            ),
            (
                self.color
                    .0
                    .iter()
                    .chain(&self.color.1)
                    .all(|&channel| not_negative(channel)),
                "the colours of an emitter must be finite numbers of zero or more",
            ),
        ];
        checks
            .into_iter()
            .find_map(|(valid, error)| (!valid).then_some(error))
            .map_or(Ok(()), Err)
    }
}

impl TryFrom<EmitterData> for Emitter {
    type Error = &'static str;

    fn try_from(data: EmitterData) -> Result<Self, Self::Error> {
        data.check()?;
        Ok(Self {
            region: data.region,
            blend: data.blend,
            rate: data.rate,
            max_particles: data.max_particles,
            position: data.position,
            spawn_radius: data.spawn_radius,
            lifetime: data.lifetime,
            velocity: data.velocity,
            velocity_spread: data.velocity_spread,
            acceleration: data.acceleration,
            drag: data.drag,
            rotation: data.rotation,
            spin: data.spin,
            size: data.size,
            color: data.color,
            ..Self::new(data.image)
        })
    }
}

impl From<&Emitter> for EmitterData {
    fn from(emitter: &Emitter) -> Self {
        Self {
            image: emitter.image,
            region: emitter.region,
            blend: emitter.blend,
            rate: emitter.rate,
            max_particles: emitter.max_particles,
            position: emitter.position,
            spawn_radius: emitter.spawn_radius,
            lifetime: emitter.lifetime,
            velocity: emitter.velocity,
            velocity_spread: emitter.velocity_spread,
            acceleration: emitter.acceleration,
            drag: emitter.drag,
            rotation: emitter.rotation,
            spin: emitter.spin,
            size: emitter.size,
            color: emitter.color,
        }
    }
}

// Written by hand rather than through `into`, which would clone the particles to drop them.
impl Serialize for Emitter {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        EmitterData::from(self).serialize(serializer)
    }
}
