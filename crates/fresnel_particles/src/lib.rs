//! Particles of the Fresnel engine: many small sprites, emitted, moved and faded, drawn among the
//! sprites without being entities of their own.
//!
//! - An [`Emitter`] is a component that emits particles from a world position: at a rate and in
//!   bursts, with random lifetimes, velocities and rotations between bounds, moved by an
//!   acceleration and a drag, their size and colour changing over their life.
//! - [`simulate_particles`] simulates every emitter, in parallel on the job system, and writes
//!   their particles to the [`Particles`](fresnel_render::Particles) of the frame, which the
//!   renderer draws: the engine runs it in the frame schedule.
//!
//! The particles of an emitter are stored as a Structure of Arrays, allocated as the emitter
//! grows and then reused, so that a running emitter does not allocate.
//!
//! How to emit particles from engine and game code is described in
//! `docs/engine/procedures/particles.md`.
//!
//! # Examples
//!
//! ```no_run
//! use std::sync::Arc;
//! use std::time::Duration;
//!
//! use fresnel_assets::{AssetConfig, Assets, Image};
//! use fresnel_ecs::{Jobs, Query, ResMut, Schedule, World};
//! use fresnel_jobs::{JobConfig, JobSystem};
//! use fresnel_math::{IsoProjection, Vec2, Vec3, WorldPos};
//! use fresnel_particles::{Emitter, simulate_particles};
//! use fresnel_render::{Blend, Particles};
//!
//! let jobs = Arc::new(JobSystem::new(JobConfig::default())?);
//! let mut assets = Assets::new(Arc::clone(&jobs), AssetConfig::new("assets"))?;
//!
//! let mut world = World::new();
//! world.insert_resource(Particles::new());
//! let spark = assets.load::<Image>("particles/spark.png");
//! world.spawn(
//!     Emitter::new(spark)
//!         .with_blend(Blend::Additive)
//!         .with_position(WorldPos::new(4.0, 2.0, 1.0))
//!         .with_velocity(Vec3::new(0.0, 0.0, 3.0), Vec3::splat(2.0))
//!         .with_acceleration(Vec3::new(0.0, 0.0, -9.8)),
//! );
//!
//! let projection = IsoProjection::new(Vec2::new(128.0, 64.0), 64.0);
//! let mut frame = Schedule::new();
//! frame.add_system(
//!     move |mut emitters: Query<&mut Emitter>, mut particles: ResMut<Particles>, jobs: Jobs| {
//!         let delta = Duration::from_millis(16);
//!         simulate_particles(&mut emitters, &mut particles, &jobs, &projection, delta);
//!     },
//! );
//! // Each frame:
//! frame.run(&mut world, &jobs);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod emitter;
mod live;
mod random;
mod simulate;

pub use crate::emitter::Emitter;
pub use crate::simulate::simulate_particles;
