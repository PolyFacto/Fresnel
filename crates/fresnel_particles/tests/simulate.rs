//! Tests of the simulation of the emitters: what they emit, how their particles move, age, die and
//! look, how they are listed for the renderer, and the simulation run from a system on the job
//! system.

mod support;

use std::time::Duration;

use fresnel_assets::{Handle, Image};
use fresnel_ecs::{Jobs, Query, Res, ResMut, Resource, Schedule, World};
use fresnel_jobs::{JobConfig, JobSystem};
use fresnel_math::{IsoProjection, Vec2, Vec3, WorldPos};
use fresnel_particles::{Emitter, simulate_particles};
use fresnel_render::{Blend, Particle, ParticleGroup, Particles, Region};
use support::TestAssets;

/// The largest error accepted on a position or a size.
const EPSILON: f32 = 1e-4;

fn projection() -> IsoProjection {
    IsoProjection::new(Vec2::new(128.0, 64.0), 64.0)
}

/// The emitters of a test, simulated on a job system with a few workers.
struct Test {
    _assets: TestAssets,
    image: Handle<Image>,
    jobs: JobSystem,
    particles: Particles,
}

impl Test {
    fn new() -> Self {
        let mut assets = TestAssets::new();
        let image = assets.image("spark.png");
        Self {
            _assets: assets,
            image,
            jobs: JobSystem::new(JobConfig { worker_count: 3 }).unwrap(),
            particles: Particles::new(),
        }
    }

    /// An emitter of the image of the test that emits nothing by itself, whose particles live
    /// long and do not move.
    fn emitter(&self) -> Emitter {
        Emitter::new(self.image)
            .with_seed(1)
            .with_rate(0.0)
            .with_lifetime(100.0, 100.0)
            .with_velocity(Vec3::ZERO, Vec3::ZERO)
    }

    /// Simulates `emitters` for `seconds`.
    fn step(&mut self, emitters: &mut [Emitter], seconds: f64) {
        simulate_particles(
            emitters,
            &mut self.particles,
            &self.jobs,
            &projection(),
            Duration::from_secs_f64(seconds),
        );
    }

    /// The particles of the only group.
    fn only_group(&self) -> (ParticleGroup, Vec<Particle>) {
        assert_eq!(self.particles.group_count(), 1);
        let (group, particles) = self.particles.groups().next().unwrap();
        (*group, particles.to_vec())
    }
}

#[test]
fn an_emitter_emits_at_its_rate_and_carries_the_fractions_over() {
    let mut test = Test::new();
    let mut emitters = [test.emitter().with_rate(3.0)];
    for frame in 1..=16_u32 {
        // 3 × 0.125 = 0.375 particle per frame, exact in binary.
        test.step(&mut emitters, 0.125);
        let expected = usize::try_from(frame * 3 / 8).unwrap();
        assert_eq!(emitters[0].len(), expected, "frame {frame}");
        assert_eq!(test.particles.len(), expected, "frame {frame}");
    }
}

#[test]
fn bursts_add_up_and_emit_once_at_the_next_simulation() {
    let mut test = Test::new();
    let mut emitters = [test.emitter()];
    emitters[0].burst(3);
    emitters[0].burst(2);
    assert!(
        emitters[0].is_empty(),
        "nothing is emitted before the simulation"
    );
    test.step(&mut emitters, 0.0);
    assert_eq!(emitters[0].len(), 5);
    test.step(&mut emitters, 0.1);
    assert_eq!(emitters[0].len(), 5);
}

#[test]
fn emission_beyond_the_cap_is_dropped() {
    let mut test = Test::new();
    let mut emitters = [test.emitter().with_rate(1_000.0).with_max_particles(10)];
    test.step(&mut emitters, 0.1);
    assert_eq!(emitters[0].len(), 10);
    emitters[0].burst(5);
    test.step(&mut emitters, 0.1);
    assert_eq!(emitters[0].len(), 10);
    assert_eq!(test.particles.len(), 10);

    // What was dropped is not emitted later.
    emitters[0].rate = 0.0;
    emitters[0].lifetime = (0.05, 0.05);
    emitters[0].max_particles = 100;
    test.step(&mut emitters, 0.0);
    assert_eq!(emitters[0].len(), 10);
}

#[test]
fn particles_die_at_the_end_of_their_lifetime() {
    let mut test = Test::new();
    let mut emitters = [test.emitter().with_lifetime(1.0, 1.0).with_size(0.0, 10.0)];
    emitters[0].burst(3);
    test.step(&mut emitters, 0.0);
    test.step(&mut emitters, 0.5);
    assert_eq!(emitters[0].len(), 3);
    emitters[0].burst(2);
    test.step(&mut emitters, 0.0);
    assert_eq!(emitters[0].len(), 5);
    test.step(&mut emitters, 0.5);
    // The first 3 died, the 2 born later are halfway through their life.
    assert_eq!(emitters[0].len(), 2);
    let (_, particles) = test.only_group();
    for particle in particles {
        assert!((particle.size - 5.0).abs() < EPSILON, "{particle:?}");
    }
    test.step(&mut emitters, 0.5);
    assert!(emitters[0].is_empty());
}

#[test]
fn random_lifetimes_stay_within_their_bounds() {
    let mut test = Test::new();
    let mut emitters = [test.emitter().with_lifetime(0.5, 1.0)];
    emitters[0].burst(1_000);
    test.step(&mut emitters, 0.0);
    test.step(&mut emitters, 0.49);
    assert_eq!(emitters[0].len(), 1_000);
    test.step(&mut emitters, 0.26);
    let left = emitters[0].len();
    assert!(left > 0 && left < 1_000, "{left}");
    test.step(&mut emitters, 0.26);
    assert!(emitters[0].is_empty());
}

/// The position of the only particle of `emitter`, after a frame of `delta` seconds `frames`
/// times.
fn position_after(emitter: Emitter, frames: u32, delta: f64) -> Vec3 {
    let mut test = Test::new();
    let mut emitters = [emitter];
    emitters[0].burst(1);
    test.step(&mut emitters, 0.0);
    for _ in 0..frames {
        test.step(&mut emitters, delta);
    }
    let (_, particles) = test.only_group();
    particles[0].position.0
}

#[test]
fn particles_follow_their_velocity_and_acceleration() {
    let test = Test::new();
    let start = Vec3::new(1.0, 2.0, 3.0);
    let velocity = Vec3::new(1.0, -2.0, 4.0);
    let acceleration = Vec3::new(0.0, 0.5, -9.8);
    let emitter = test
        .emitter()
        .with_position(WorldPos(start))
        .with_velocity(velocity, Vec3::ZERO)
        .with_acceleration(acceleration);
    let time = 1.2_f32;
    let expected = start + velocity * time + acceleration * time * time / 2.0;
    for (frames, delta) in [(1, 1.2), (12, 0.1), (72, 1.2 / 72.0)] {
        let position = position_after(emitter.clone(), frames, delta);
        assert!(
            (position - expected).length() < EPSILON,
            "{frames} frames: {position} instead of {expected}"
        );
    }
}

#[test]
fn drag_slows_the_particles_whatever_the_frame_rate() {
    let test = Test::new();
    let velocity = Vec3::new(3.0, 0.0, 2.0);
    let acceleration = Vec3::new(0.0, 0.0, -9.8);
    let drag = 1.5_f32;
    let emitter = test
        .emitter()
        .with_velocity(velocity, Vec3::ZERO)
        .with_acceleration(acceleration)
        .with_drag(drag);
    let time = 2.0_f32;
    // dv/dt = a - k v, from the origin.
    let terminal = acceleration / drag;
    let expected = terminal * time + (velocity - terminal) * (1.0 - (-drag * time).exp()) / drag;
    for (frames, delta) in [(1, 2.0), (20, 0.1), (120, 2.0 / 120.0)] {
        let position = position_after(emitter.clone(), frames, delta);
        assert!(
            (position - expected).length() < EPSILON,
            "{frames} frames: {position} instead of {expected}"
        );
    }
}

#[test]
fn size_colour_and_rotation_change_over_the_life_of_a_particle() {
    let mut test = Test::new();
    let mut emitters = [test
        .emitter()
        .with_lifetime(1.0, 1.0)
        .with_size(10.0, 20.0)
        .with_color([1.0, 0.0, 0.0, 1.0], [0.0, 0.0, 2.0, 0.0])
        .with_rotation(0.5, 0.5)
        .with_spin(2.0, 2.0)];
    emitters[0].burst(1);
    test.step(&mut emitters, 0.0);
    let (_, particles) = test.only_group();
    assert_eq!(particles[0].size, 10.0);
    assert_eq!(particles[0].color, [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(particles[0].rotation, 0.5);

    test.step(&mut emitters, 0.25);
    let (_, particles) = test.only_group();
    let particle = particles[0];
    assert!((particle.size - 12.5).abs() < EPSILON, "{particle:?}");
    let expected = [0.75, 0.0, 0.5, 0.75];
    for (channel, expected) in particle.color.iter().zip(expected) {
        assert!((channel - expected).abs() < EPSILON, "{particle:?}");
    }
    assert!((particle.rotation - 1.0).abs() < EPSILON, "{particle:?}");
}

#[test]
fn particles_are_born_within_the_spawn_radius() {
    let mut test = Test::new();
    let centre = Vec3::new(5.0, 5.0, 1.0);
    let mut emitters = [test
        .emitter()
        .with_position(WorldPos(centre))
        .with_spawn_radius(2.0)];
    emitters[0].burst(500);
    test.step(&mut emitters, 0.0);
    let (_, particles) = test.only_group();
    let farthest = particles
        .iter()
        .map(|particle| (particle.position.0 - centre).length())
        .fold(0.0_f32, f32::max);
    assert!(farthest <= 2.0 + EPSILON && farthest > 1.5, "{farthest}");
}

#[test]
fn each_emitter_with_particles_gives_a_group_of_its_settings() {
    let mut test = Test::new();
    let region = Region::new(0, 0, 8, 8);
    let position = WorldPos::new(3.0, 4.0, 0.5);
    let mut emitters = [
        test.emitter(),
        test.emitter()
            .with_region(region)
            .with_blend(Blend::Additive)
            .with_position(position),
    ];
    emitters[1].burst(4);
    test.step(&mut emitters, 0.0);
    let (group, particles) = test.only_group();
    assert_eq!(
        group,
        ParticleGroup {
            image: test.image,
            region: Some(region),
            blend: Blend::Additive,
            position,
        }
    );
    assert_eq!(particles.len(), 4);

    // Once its particles are dead, no group.
    test.step(&mut emitters, 100.0);
    assert_eq!(test.particles.group_count(), 0);
    assert!(test.particles.is_empty());
}

#[test]
fn particles_blended_by_their_opacity_are_listed_from_the_back_to_the_front() {
    let mut test = Test::new();
    let spread = Vec3::splat(5.0);
    let mut emitters = [
        test.emitter()
            .with_velocity(Vec3::ZERO, spread)
            .with_spawn_radius(3.0)
            .with_max_particles(40_000),
        test.emitter()
            .with_velocity(Vec3::ZERO, spread)
            .with_blend(Blend::Additive),
    ];
    // More than one job of particles, so that the sorted particles are written by several jobs.
    emitters[0].burst(40_000);
    emitters[1].burst(10);
    test.step(&mut emitters, 0.0);
    test.step(&mut emitters, 0.1);
    let projection = projection();
    let (group, particles) = test.particles.groups().next().unwrap();
    assert_eq!(group.blend, Blend::Alpha);
    assert_eq!(particles.len(), 40_000);
    let depths: Vec<f32> = particles
        .iter()
        .map(|particle| projection.depth(particle.position))
        .collect();
    assert!(depths.windows(2).all(|pair| pair[0] <= pair[1]));
}

#[test]
fn a_running_emitter_does_not_grow_its_memory() {
    let mut test = Test::new();
    let mut emitters = [test
        .emitter()
        .with_rate(2_000.0)
        .with_max_particles(300)
        .with_lifetime(0.1, 0.4)
        .with_velocity(Vec3::ZERO, Vec3::ONE)];
    let frame = 1.0 / 60.0;
    for _ in 0..60 {
        test.step(&mut emitters, frame);
    }
    let capacity = emitters[0].capacity();
    assert!((300..=600).contains(&capacity), "{capacity}");
    for _ in 0..600 {
        test.step(&mut emitters, frame);
        assert!(emitters[0].len() <= 300);
    }
    assert!(!emitters[0].is_empty());
    assert_eq!(emitters[0].capacity(), capacity);
}

#[test]
fn emitters_draw_different_random_values_unless_seeded_alike() {
    let mut test = Test::new();
    let spread = Vec3::ONE;
    let unseeded = |test: &Test| Emitter::new(test.image).with_velocity(Vec3::ZERO, spread);
    let mut emitters = [unseeded(&test), unseeded(&test)];
    let mut seeded = [
        test.emitter()
            .with_velocity(Vec3::ZERO, spread)
            .with_seed(9),
        test.emitter()
            .with_velocity(Vec3::ZERO, spread)
            .with_seed(9),
    ];
    for emitter in emitters.iter_mut().chain(&mut seeded) {
        emitter.burst(10);
    }
    test.step(&mut emitters, 0.0);
    test.step(&mut emitters, 0.5);
    let groups: Vec<Vec<Particle>> = test
        .particles
        .groups()
        .map(|(_, particles)| particles.to_vec())
        .collect();
    assert_ne!(groups[0], groups[1]);
    test.step(&mut seeded, 0.0);
    test.step(&mut seeded, 0.5);
    let groups: Vec<Vec<Particle>> = test
        .particles
        .groups()
        .map(|(_, particles)| particles.to_vec())
        .collect();
    assert_eq!(groups[0], groups[1]);
}

#[test]
fn settings_out_of_range_emit_nothing_or_are_read_as_zero() {
    let mut test = Test::new();
    let mut emitters = [
        test.emitter().with_rate(f32::NAN),
        test.emitter().with_lifetime(0.0, 1.0),
        test.emitter().with_lifetime(f32::NAN, 1.0),
        test.emitter()
            .with_position(WorldPos::new(f32::INFINITY, 0.0, 0.0)),
        test.emitter()
            .with_drag(-3.0)
            .with_velocity(Vec3::new(1.0, 0.0, 0.0), Vec3::splat(f32::NAN))
            .with_size(f32::NAN, -1.0)
            .with_color([f32::NAN, -1.0, 2.0, 1.0], [1.0; 4]),
    ];
    emitters[0].rate = f32::NAN;
    for emitter in &mut emitters[1..] {
        emitter.burst(1);
    }
    test.step(&mut emitters, 1.0);
    test.step(&mut emitters, 1.0);
    let (_, particles) = test.only_group();
    let particle = particles[0];
    // Born after the first frame, moved by the second without drag nor spread.
    assert!((particle.position.0 - Vec3::new(1.0, 0.0, 0.0)).length() < EPSILON);
    assert_eq!(particle.size, 0.0);
    assert!((particle.color[0] - 0.01).abs() < EPSILON, "{particle:?}");
    assert_eq!(particle.color[1], 0.01);
}

#[test]
fn endless_lifetimes_never_end() {
    let mut test = Test::new();
    let mut emitters = [test.emitter().with_lifetime(1.0, f32::INFINITY)];
    emitters[0].burst(20);
    test.step(&mut emitters, 0.0);
    test.step(&mut emitters, 1_000.0);
    assert_eq!(emitters[0].len(), 20);
}

/// The time and the projection of a frame, which the system of the tests simulates the emitters
/// by.
struct FrameClock {
    delta: Duration,
    projection: IsoProjection,
}

impl Resource for FrameClock {}

/// The system of the tests: the one the engine runs in its frame schedule.
fn simulate(
    mut emitters: Query<&mut Emitter>,
    mut particles: ResMut<Particles>,
    jobs: Jobs,
    clock: Res<FrameClock>,
) {
    simulate_particles(
        &mut emitters,
        &mut particles,
        &jobs,
        &clock.projection,
        clock.delta,
    );
}

/// The groups of particles of 30 frames of a world of emitters, large and small, sorted and not,
/// simulated by a system on a job system of `workers` workers.
fn frames_on(workers: usize) -> Vec<(ParticleGroup, Vec<Particle>)> {
    let mut assets = TestAssets::new();
    let image = assets.image("smoke.png");
    let mut world = World::new();
    world.insert_resource(Particles::new());
    world.insert_resource(FrameClock {
        delta: Duration::from_millis(16),
        projection: projection(),
    });
    let spread = Vec3::new(2.0, 2.0, 1.0);
    for (seed, blend, rate) in [
        (1, Blend::Additive, 2_000_000.0),
        (2, Blend::Alpha, 1_000_000.0),
        (3, Blend::Alpha, 300.0),
        (4, Blend::Additive, 0.0),
    ] {
        world.spawn(
            Emitter::new(image)
                .with_seed(seed)
                .with_blend(blend)
                .with_rate(rate)
                .with_max_particles(50_000)
                .with_lifetime(0.1, 0.3)
                .with_velocity(Vec3::new(0.0, 0.0, 1.0), spread)
                .with_acceleration(Vec3::new(0.0, 0.0, -9.8))
                .with_drag(0.5)
                .with_spin(-1.0, 1.0)
                .with_size(4.0, 1.0),
        );
    }
    let jobs = JobSystem::new(JobConfig {
        worker_count: workers,
    })
    .unwrap();
    let mut frame = Schedule::new();
    frame.add_system(simulate);
    for _ in 0..30 {
        frame.run(&mut world, &jobs);
    }
    let particles = world.resource::<Particles>().unwrap();
    particles
        .groups()
        .map(|(group, particles)| (*group, particles.to_vec()))
        .collect()
}

#[test]
fn a_system_gives_the_same_particles_on_one_thread_and_on_several() {
    let alone = frames_on(0);
    let shared = frames_on(4);
    assert_eq!(
        alone.len(),
        3,
        "the emitter without particles gives no group"
    );
    let counts: Vec<usize> = alone.iter().map(|(_, particles)| particles.len()).collect();
    assert!(counts[0] == 50_000 && counts[1] > 30_000, "{counts:?}");
    assert_eq!(alone, shared);
}
