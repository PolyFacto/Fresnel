//! The live particles of an emitter, stored as a Structure of Arrays: how they move, age, die and
//! are born, and how they are written for the renderer.

use std::fmt;

use fresnel_jobs::JobSystem;
use fresnel_math::glam::Vec4;
use fresnel_math::{IsoProjection, Vec3, WorldPos};
use fresnel_render::Particle;

use crate::random::Random;

/// The particles a job handles: enough work to be worth waking a sleeping worker, which takes
/// tens of microseconds (see `jobs.md`), and few enough that a large emitter spreads over every
/// worker. Smaller jobs, measured down to 1,024 particles, made the emitters of a few thousand
/// particles slower.
pub(crate) const PARTICLES_PER_JOB: usize = 16_384;

/// Below this drag step, the drag times the time of the frame, the motion uses the series of its
/// exponential, whose difference with `1.0` would be lost to rounding.
const SMALL_DRAG_STEP: f64 = 1e-3;
/// `1 / 3!`, a coefficient of the series of the exponential.
const INV_FACTORIAL_3: f64 = 1.0 / 6.0;
/// `1 / 4!`, a coefficient of the series of the exponential.
const INV_FACTORIAL_4: f64 = 1.0 / 24.0;

/// From this many particles on, an emitter sorts them by a radix sort, whose time grows linearly
/// with their number, rather than by comparisons, which need no buckets to clear.
const RADIX_SORT_MIN: usize = 1_024;
/// The bits of the depth each pass of the radix sort sorts by.
const RADIX_BITS: u32 = 11;
/// The buckets of a pass of the radix sort.
const RADIX_BUCKETS: usize = 1 << RADIX_BITS;
/// The passes of the radix sort, which together cover the 32 bits of the depth.
const RADIX_PASSES: usize = u32::BITS.div_ceil(RADIX_BITS) as usize;

/// How one frame moves, turns and ages the particles of an emitter.
///
/// Under a constant acceleration `a` and a drag `k` proportional to the velocity, `dv/dt = a - k
/// v`, whose closed form over a time `t` is:
///
/// - `v(t) = v e^(-k t) + a (1 - e^(-k t)) / k`;
/// - `p(t) = p + v (1 - e^(-k t)) / k + a (t - (1 - e^(-k t)) / k) / k`.
///
/// The particles therefore follow the same path whatever the frame rate.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Motion {
    /// The time of the frame, in seconds.
    delta: f32,
    /// `e^(-k t)`: what is left of the velocity after the frame.
    damping: f32,
    /// `(1 - e^(-k t)) / k`: how far the velocity moves a particle, `t` without drag.
    velocity_step: f32,
    /// How far the acceleration moves a particle: `a (t - velocity_step) / k`, `a t² / 2` without
    /// drag.
    displacement: Vec3,
    /// How much the acceleration adds to the velocity: `a velocity_step`.
    velocity_gain: Vec3,
}

impl Motion {
    /// The motion of a frame of `delta` seconds, under `acceleration`, in world units per second
    /// squared, and `drag`, per second, finite and not negative.
    pub(crate) fn new(acceleration: Vec3, drag: f32, delta: f64) -> Self {
        let drag = f64::from(drag);
        let step = drag * delta;
        let (damping, velocity_step, acceleration_step) = if step < SMALL_DRAG_STEP {
            let velocity_step = delta * (1.0 - step / 2.0 + step * step * INV_FACTORIAL_3);
            let acceleration_step =
                delta * delta * (0.5 - step * INV_FACTORIAL_3 + step * step * INV_FACTORIAL_4);
            ((-step).exp(), velocity_step, acceleration_step)
        } else {
            let damping = (-step).exp();
            let velocity_step = (1.0 - damping) / drag;
            (damping, velocity_step, (delta - velocity_step) / drag)
        };
        #[expect(
            clippy::cast_possible_truncation,
            reason = "computed in f64 for precision, used in f32 like the particles"
        )]
        let [delta, damping, velocity_step, acceleration_step] =
            [delta, damping, velocity_step, acceleration_step].map(|value| value as f32);
        Self {
            delta,
            damping,
            velocity_step,
            displacement: acceleration * acceleration_step,
            velocity_gain: acceleration * velocity_step,
        }
    }
}

/// How the particles of an emitter are born, with every value valid.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Spawn {
    /// The world position they are born around.
    pub(crate) position: Vec3,
    /// How far from the position they can be born.
    pub(crate) radius: f32,
    /// The shortest and the longest they live, in seconds, the shortest greater than zero.
    pub(crate) lifetime: (f32, f32),
    /// Their velocity at birth, in world units per second.
    pub(crate) velocity: Vec3,
    /// How much their velocity varies, up or down, along each axis.
    pub(crate) spread: Vec3,
    /// The range of their rotation at birth, in radians.
    pub(crate) rotation: (f32, f32),
    /// The range of their speed of rotation, in radians per second.
    pub(crate) spin: (f32, f32),
}

/// How the particles of an emitter look over their life, with every value valid.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Look {
    /// The size at birth, in reference pixels.
    size: f32,
    /// How much the size changes from birth to death.
    size_change: f32,
    /// The colour at birth.
    color: Vec4,
    /// How much the colour changes from birth to death.
    color_change: Vec4,
}

impl Look {
    /// The look of particles whose size goes from `size.0` to `size.1`, and their colour from
    /// `color.0` to `color.1`, over their life.
    pub(crate) fn new(size: (f32, f32), color: ([f32; 4], [f32; 4])) -> Self {
        let start = Vec4::from_array(color.0);
        Self {
            size: size.0,
            size_change: size.1 - size.0,
            color: start,
            color_change: Vec4::from_array(color.1) - start,
        }
    }

    /// The particle at `position`, turned by `rotation`, `progress` through its life.
    #[inline]
    fn particle(&self, position: Vec3, progress: f32, rotation: f32) -> Particle {
        Particle {
            position: WorldPos(position),
            size: self.size + self.size_change * progress,
            rotation,
            color: (self.color + self.color_change * progress).to_array(),
        }
    }
}

/// The live particles of an emitter, one array per field, with the buffers its frames reuse.
///
/// Every array grows to the most particles the emitter held, and is never shrunk, so that a
/// running emitter does not allocate.
#[derive(Clone, Default)]
pub(crate) struct Live {
    /// The world position of each particle.
    positions: Vec<Vec3>,
    /// The velocity of each particle, in world units per second.
    velocities: Vec<Vec3>,
    /// How far each particle is through its life: `0.0` at birth, `1.0` at death.
    progress: Vec<f32>,
    /// How fast each particle goes through its life: the inverse of its lifetime, in seconds.
    progress_rates: Vec<f32>,
    /// The rotation of each particle, in radians.
    rotations: Vec<f32>,
    /// The speed of rotation of each particle, in radians per second.
    spins: Vec<f32>,
    /// The indices of the particles that died in the frame: each chunk of particles writes its
    /// own at the start of its own chunk of this array.
    dead: Vec<u32>,
    /// How many particles died in each chunk.
    dead_counts: Vec<u32>,
    /// The particles sorted from the back to the front, by their sort key.
    order: Vec<u64>,
    /// The other buffer of the radix sort of `order`.
    order_scratch: Vec<u64>,
    /// The number of keys in each bucket of each pass of the radix sort of `order`.
    radix_counts: Vec<u32>,
}

impl fmt::Debug for Live {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Live")
            .field("len", &self.len())
            .field("capacity", &self.capacity())
            .finish_non_exhaustive()
    }
}

/// The particles of one job, and where it writes those that die.
struct Chunk<'a> {
    /// The index of the first particle of the chunk, among those of the emitter.
    first: u32,
    positions: &'a mut [Vec3],
    velocities: &'a mut [Vec3],
    progress: &'a mut [f32],
    progress_rates: &'a [f32],
    rotations: &'a mut [f32],
    spins: &'a [f32],
    /// Where the chunk writes the indices of the particles that die, from its start.
    dead: &'a mut [u32],
    /// How many particles of the chunk died.
    dead_count: &'a mut u32,
}

impl Chunk<'_> {
    /// Moves, turns and ages the particles of the chunk by `motion`, and lists those that die.
    fn advance(self, motion: Motion) {
        let mut dead = 0;
        let particles = self
            .positions
            .iter_mut()
            .zip(self.velocities.iter_mut())
            .zip(self.progress.iter_mut())
            .zip(self.progress_rates)
            .zip(self.rotations.iter_mut())
            .zip(self.spins);
        for (index, (((((position, velocity), progress), rate), rotation), spin)) in
            (self.first..).zip(particles)
        {
            *position += *velocity * motion.velocity_step + motion.displacement;
            *velocity = *velocity * motion.damping + motion.velocity_gain;
            *rotation += spin * motion.delta;
            *progress += rate * motion.delta;
            // Written whether it died or not, and kept only if it did: no branch per particle.
            self.dead[dead] = index;
            dead += usize::from(*progress >= 1.0);
        }
        *self.dead_count =
            u32::try_from(dead).expect("an emitter holds at most `u32::MAX` particles");
    }
}

impl Live {
    /// The number of live particles.
    pub(crate) fn len(&self) -> usize {
        self.positions.len()
    }

    /// The number of particles the arrays hold memory for.
    pub(crate) fn capacity(&self) -> usize {
        self.positions.capacity()
    }

    /// Moves, turns and ages every particle by `motion`, then removes those whose life is over,
    /// on `jobs` when there are enough of them.
    pub(crate) fn advance(&mut self, motion: Motion, jobs: &JobSystem) {
        let len = self.len();
        if len == 0 {
            return;
        }
        self.dead.resize(len, 0);
        self.dead_counts.resize(len.div_ceil(PARTICLES_PER_JOB), 0);
        let chunks = self
            .positions
            .chunks_mut(PARTICLES_PER_JOB)
            .zip(self.velocities.chunks_mut(PARTICLES_PER_JOB))
            .zip(self.progress.chunks_mut(PARTICLES_PER_JOB))
            .zip(self.progress_rates.chunks(PARTICLES_PER_JOB))
            .zip(self.rotations.chunks_mut(PARTICLES_PER_JOB))
            .zip(self.spins.chunks(PARTICLES_PER_JOB))
            .zip(self.dead.chunks_mut(PARTICLES_PER_JOB))
            .zip(self.dead_counts.iter_mut())
            .enumerate()
            .map(
                |(
                    index,
                    (
                        (
                            (
                                ((((positions, velocities), progress), progress_rates), rotations),
                                spins,
                            ),
                            dead,
                        ),
                        dead_count,
                    ),
                )| Chunk {
                    first: u32::try_from(index * PARTICLES_PER_JOB)
                        .expect("an emitter holds at most `u32::MAX` particles"),
                    positions,
                    velocities,
                    progress,
                    progress_rates,
                    rotations,
                    spins,
                    dead,
                    dead_count,
                },
            );
        run_chunks(jobs, chunks, |chunk| chunk.advance(motion));
        self.remove_dead();
    }

    /// Removes the particles that died, listed by the chunks of [`advance`](Self::advance): the
    /// living particles from the end of the arrays fill their places, so that only as many
    /// particles move as died.
    fn remove_dead(&mut self) {
        // The indices of the dead particles, gathered at the start of `dead`, in increasing order.
        let mut dead_len = 0;
        for (chunk, &count) in self.dead_counts.iter().enumerate() {
            let start = chunk * PARTICLES_PER_JOB;
            let count = count as usize;
            self.dead.copy_within(start..start + count, dead_len);
            dead_len += count;
        }
        if dead_len == 0 {
            return;
        }
        let len = self.len();
        let new_len = len - dead_len;
        let dead = &self.dead[..dead_len];
        // The dead particles past `new_len`, from the last one, which the living particles past
        // it skip.
        let mut dead_from_end = dead.iter().rev().copied().peekable();
        let mut source = len;
        // There are as many dead particles before `new_len` as living ones from it.
        for &hole in dead.iter().take_while(|&&hole| (hole as usize) < new_len) {
            loop {
                source -= 1;
                if dead_from_end
                    .next_if(|&last| last as usize == source)
                    .is_none()
                {
                    break;
                }
            }
            let hole = hole as usize;
            self.positions[hole] = self.positions[source];
            self.velocities[hole] = self.velocities[source];
            self.progress[hole] = self.progress[source];
            self.progress_rates[hole] = self.progress_rates[source];
            self.rotations[hole] = self.rotations[source];
            self.spins[hole] = self.spins[source];
        }
        self.positions.truncate(new_len);
        self.velocities.truncate(new_len);
        self.progress.truncate(new_len);
        self.progress_rates.truncate(new_len);
        self.rotations.truncate(new_len);
        self.spins.truncate(new_len);
    }

    /// Adds `count` particles, born as `spawn` says, drawing their random values from `random`.
    pub(crate) fn emit(&mut self, count: usize, spawn: &Spawn, random: &mut Random) {
        self.positions.reserve(count);
        self.velocities.reserve(count);
        self.progress.reserve(count);
        self.progress_rates.reserve(count);
        self.rotations.reserve(count);
        self.spins.reserve(count);
        for _ in 0..count {
            let offset = if spawn.radius > 0.0 {
                random.in_ball() * spawn.radius
            } else {
                Vec3::ZERO
            };
            self.positions.push(spawn.position + offset);
            self.velocities
                .push(spawn.velocity + spawn.spread * random.signed_vec3());
            let lifetime = random.between(spawn.lifetime.0, spawn.lifetime.1);
            // An endless lifetime, or the `0 × ∞` of a range that ends at infinity, never ends. A
            // lifetime so short that its inverse is infinite ends at the next frame, without the
            // `∞ × 0` of a frame of no time.
            let rate = if lifetime.is_finite() {
                lifetime.recip().min(f32::MAX)
            } else {
                0.0
            };
            self.progress.push(0.0);
            self.progress_rates.push(rate);
            self.rotations
                .push(random.between(spawn.rotation.0, spawn.rotation.1));
            self.spins.push(random.between(spawn.spin.0, spawn.spin.1));
        }
    }

    /// Writes each particle to `out`, which holds as many, as `look` says: from the back to the
    /// front through `sorted` when there is one, in any order otherwise. Runs on `jobs` when there
    /// are enough particles.
    pub(crate) fn write(
        &mut self,
        out: &mut [Particle],
        look: &Look,
        sorted: Option<&IsoProjection>,
        jobs: &JobSystem,
    ) {
        debug_assert_eq!(
            out.len(),
            self.len(),
            "one particle written per live particle"
        );
        let positions = &self.positions;
        let progress = &self.progress;
        let rotations = &self.rotations;
        if let Some(projection) = sorted {
            self.order.clear();
            self.order.extend(
                positions.iter().zip(0..).map(|(&position, index)| {
                    sort_key(projection.depth(WorldPos(position)), index)
                }),
            );
            sort_keys(
                &mut self.order,
                &mut self.order_scratch,
                &mut self.radix_counts,
            );
            let chunks = out
                .chunks_mut(PARTICLES_PER_JOB)
                .zip(self.order.chunks(PARTICLES_PER_JOB));
            run_chunks(jobs, chunks, |(out, order)| {
                for (particle, &key) in out.iter_mut().zip(order) {
                    let index = key_index(key);
                    *particle = look.particle(positions[index], progress[index], rotations[index]);
                }
            });
        } else {
            let chunks = out
                .chunks_mut(PARTICLES_PER_JOB)
                .zip(positions.chunks(PARTICLES_PER_JOB))
                .zip(progress.chunks(PARTICLES_PER_JOB))
                .zip(rotations.chunks(PARTICLES_PER_JOB));
            run_chunks(jobs, chunks, |(((out, positions), progress), rotations)| {
                let particles = positions.iter().zip(progress).zip(rotations);
                for (particle, ((&position, &progress), &rotation)) in out.iter_mut().zip(particles)
                {
                    *particle = look.particle(position, progress, rotation);
                }
            });
        }
    }
}

/// Runs `work` on each chunk: on the calling thread when there is only one, each on its own job
/// of `jobs` otherwise.
fn run_chunks<T: Send>(
    jobs: &JobSystem,
    chunks: impl ExactSizeIterator<Item = T>,
    work: impl Fn(T) + Sync,
) {
    if chunks.len() <= 1 {
        chunks.for_each(work);
        return;
    }
    let work = &work;
    jobs.scope(|s| {
        for chunk in chunks {
            s.spawn(move || work(chunk));
        }
    });
}

/// The key that sorts the particle `index` of depth `depth` among the others, from the back to
/// the front: its depth in the high bits, as an integer of the same order, then its index.
fn sort_key(depth: f32, index: u32) -> u64 {
    let bits = depth.to_bits();
    // The bits of a positive float grow with it, and those of a negative one shrink: flipping all
    // the bits of the negative ones and the sign of the positive ones orders them all.
    let ordered = if bits >> (u32::BITS - 1) == 1 {
        !bits
    } else {
        bits | (1 << (u32::BITS - 1))
    };
    (u64::from(ordered) << u32::BITS) | u64::from(index)
}

/// Sorts `keys`, made by [`sort_key`] in the order of the indices, by their depth, using
/// `scratch` and `counts` as buffers: the keys of the same depth stay in the order of their indices, so the
/// result is the one of a sort of the whole keys.
///
/// Many keys are sorted by a radix sort of the bits of the depth, least significant digit first:
/// a few linear passes, rather than the `n log n` comparisons of a comparison sort. A pass whose
/// digit is the same for every key, such as the sign and the exponent of the depths of an emitter
/// whose particles are close together, is skipped.
fn sort_keys(keys: &mut Vec<u64>, scratch: &mut Vec<u64>, counts: &mut Vec<u32>) {
    if keys.len() < RADIX_SORT_MIN {
        keys.sort_unstable();
        return;
    }
    let digit = |key: u64, pass: usize| {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "masked to the bits of one bucket"
        )]
        let digit = (key >> (u32::BITS as usize + pass * RADIX_BITS as usize)) as usize;
        digit & (RADIX_BUCKETS - 1)
    };
    let len = u32::try_from(keys.len()).expect("an emitter holds at most `u32::MAX` particles");
    counts.clear();
    counts.resize(RADIX_BUCKETS * RADIX_PASSES, 0);
    for &key in keys.iter() {
        for (pass, count) in counts
            .as_chunks_mut::<RADIX_BUCKETS>()
            .0
            .iter_mut()
            .enumerate()
        {
            count[digit(key, pass)] += 1;
        }
    }
    scratch.resize(keys.len(), 0);
    for (pass, count) in counts
        .as_chunks_mut::<RADIX_BUCKETS>()
        .0
        .iter_mut()
        .enumerate()
    {
        if count.contains(&len) {
            continue;
        }
        // Where each bucket starts.
        let mut start = 0;
        for bucket in count.iter_mut() {
            let size = *bucket;
            *bucket = start;
            start += size;
        }
        for &key in keys.iter() {
            let bucket = &mut count[digit(key, pass)];
            scratch[*bucket as usize] = key;
            *bucket += 1;
        }
        std::mem::swap(keys, scratch);
    }
}

/// The index of the particle of a key of [`sort_key`].
fn key_index(key: u64) -> usize {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the low 32 bits of the key are the index"
    )]
    let index = key as u32;
    index as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sort_keys_follow_the_depth() {
        let depths = [-10.0, -1.5, -0.0, 0.0, 0.25, 3.0, 1e9];
        let keys: Vec<u64> = depths
            .iter()
            .zip(0..)
            .map(|(&depth, index)| sort_key(depth, index))
            .collect();
        assert!(keys.windows(2).all(|pair| pair[0] < pair[1]), "{keys:?}");
        assert!(
            keys.iter()
                .zip(0..)
                .all(|(&key, index)| key_index(key) == index)
        );
    }

    #[test]
    fn the_radix_sort_gives_the_order_of_a_comparison_sort() {
        let mut random = Random::new(5);
        for len in [0, 10, RADIX_SORT_MIN, 50_000] {
            let mut keys: Vec<u64> = (0..len)
                .map(|index| {
                    // Many ties, close depths, and some far away.
                    let depth = match index % 3 {
                        0 => random.between(-1.0, 1.0),
                        1 => (random.between(0.0, 10.0)).floor(),
                        _ => random.between(-1e6, 1e6),
                    };
                    sort_key(depth, u32::try_from(index).unwrap())
                })
                .collect();
            let mut expected = keys.clone();
            expected.sort_unstable();
            sort_keys(&mut keys, &mut Vec::new(), &mut Vec::new());
            assert_eq!(keys, expected, "{len} keys");
        }
        // Depths that share their top digits.
        let mut keys: Vec<u64> = (0..5_000_u32)
            .map(|index| {
                sort_key(
                    1.0 + f32::from(u16::try_from(index % 100).unwrap()) * 1e-3,
                    index,
                )
            })
            .collect();
        let mut expected = keys.clone();
        expected.sort_unstable();
        sort_keys(&mut keys, &mut Vec::new(), &mut Vec::new());
        assert_eq!(keys, expected);
    }

    #[test]
    fn the_dead_particles_of_every_chunk_are_removed_and_the_others_kept_whole() {
        let len = PARTICLES_PER_JOB * 3 + 5;
        let mut live = Live::default();
        for index in 0..len {
            #[expect(clippy::cast_precision_loss, reason = "small indices")]
            let value = index as f32;
            live.positions.push(Vec3::new(value, 0.0, 0.0));
            live.velocities.push(Vec3::ZERO);
            live.progress.push(0.0);
            // One particle in 7 dies at the next frame, and the last one.
            let dies = index % 7 == 0 || index == len - 1;
            live.progress_rates.push(if dies { 2.0 } else { 0.0 });
            live.rotations.push(value);
            live.spins.push(0.0);
        }
        let jobs = JobSystem::new(fresnel_jobs::JobConfig { worker_count: 2 }).unwrap();
        live.advance(Motion::new(Vec3::ZERO, 0.0, 0.5), &jobs);

        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "small indices"
        )]
        let mut kept: Vec<usize> = live
            .positions
            .iter()
            .map(|position| position.x as usize)
            .collect();
        kept.sort_unstable();
        let expected: Vec<usize> = (0..len)
            .filter(|&index| index % 7 != 0 && index != len - 1)
            .collect();
        assert_eq!(kept, expected);
        assert_eq!(live.len(), expected.len());
        // Each particle moved with all its fields.
        for (position, rotation) in live.positions.iter().zip(&live.rotations) {
            assert_eq!(position.x, *rotation);
        }
        assert!(live.progress_rates.iter().all(|&rate| rate == 0.0));
    }

    #[test]
    fn the_series_of_a_small_drag_meets_the_exponential() {
        let acceleration = Vec3::new(0.0, 0.0, -10.0);
        let delta = 0.1;
        // Just below and just above the threshold of the series.
        let below = Motion::new(acceleration, 0.009_99, delta);
        let above = Motion::new(acceleration, 0.010_01, delta);
        assert!((below.damping - above.damping).abs() < 1e-5);
        assert!((below.velocity_step - above.velocity_step).abs() < 1e-6);
        assert!((below.displacement - above.displacement).length() < 1e-6);
        let none = Motion::new(acceleration, 0.0, delta);
        assert_eq!(none.damping, 1.0);
        assert!((none.velocity_step - 0.1).abs() < 1e-7);
        assert!((none.displacement.z + 0.05).abs() < 1e-6);
    }
}
