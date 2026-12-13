//! Application skeleton of the Fresnel engine: a fixed-timestep simulation decoupled from presentation
//! (ADR 0011), runnable headless (ADR 0012).
//!
//! An [`App`] holds a [`World`](fresnel_ecs::World) and three schedules:
//!
//! - the **simulation**, run at a fixed rate ([`FixedTimestep`]): 0, 1 or several ticks per frame, as real
//!   time requires. Its systems read [`SimulationTime`], draw from seeded [`RngStream`]s and consume
//!   [`InputCommands`], and report what happens as [`TickEvents`]; they never read the wall clock, the window
//!   or raw input, so that the same seed and the same commands replay the same game;
//! - the **input** schedule, run before each tick of a frame, which turns what the player does into the
//!   commands of that tick;
//! - the **presentation**, run once per frame, which reads the game state and [`FrameTime`] to draw between
//!   two ticks: an entity's [`Position`] keeps where it stood at the previous tick, so that it can be drawn
//!   moving smoothly at any frame rate. A placed entity may also be turned by quarter turns about Z
//!   ([`Turn`]): a piece of a course, its collision and its sprite turned together.
//!
//! [`App::run_ticks`] runs the simulation alone, with no window, GPU or audio: tests, replays, a dedicated
//! server. This crate depends on no presentation crate, so that such a server builds without them.
//!
//! ```
//! use std::time::Duration;
//!
//! use fresnel_app::{App, AppSettings, InputCommands, RngStream, RngStreamName, SimulationTime};
//! use fresnel_ecs::{Res, ResMut, Resource};
//! use fresnel_jobs::JobSystem;
//!
//! /// Commands of the player.
//! enum Command { Shoot }
//!
//! /// Randomness of the shots.
//! struct ShotRng;
//! impl RngStreamName for ShotRng {
//!     const NAME: &'static str = "gameplay.shots";
//! }
//!
//! #[derive(Default)]
//! struct Score { hits: u32, misses: u32 }
//! impl Resource for Score {}
//!
//! fn shoot(commands: Res<InputCommands<Command>>, mut rng: ResMut<RngStream<ShotRng>>, mut score: ResMut<Score>) {
//!     for Command::Shoot in commands.current() {
//!         if rng.next_f32() < 0.5 { score.hits += 1 } else { score.misses += 1 }
//!     }
//! }
//!
//! let jobs = JobSystem::new()?;
//! let mut app = App::new(AppSettings::new(42));
//! app.add_rng_stream::<ShotRng>();
//! app.add_input_stream::<Command>();
//! app.world_mut().insert_resource(Score::default());
//! let (schedule, world) = app.simulation_mut();
//! let gameplay = schedule.add_stage("gameplay.simulation");
//! schedule.add_system(world, gameplay, "gameplay.shoot", shoot);
//!
//! app.send_input(Command::Shoot);
//! app.run_ticks(10, &jobs)?;                          // headless: as fast as possible
//! app.frame(Duration::from_millis(50), &jobs)?;       // windowed: 50 ms of real time, 3 ticks at 60 Hz
//! assert_eq!(app.next_tick(), 13);
//! let score = app.world().resource::<Score>().expect("inserted above");
//! assert_eq!(score.hits + score.misses, 1);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # Features
//!
//! - `profiling`: records a zone per frame (`app.frame`) and per tick (`app.tick`), and counts the ticks run
//!   (`app.ticks`) and dropped by the spiral-of-death clamp (`app.dropped_ticks`), through `fresnel_core`'s
//!   profiling.
//!
//! Design notes: `docs/architecture/app.md`.

#![forbid(unsafe_code)]

mod action_snapshot;
mod app;
mod input;
mod phase;
mod position;
mod rng_stream;
mod simulation;
mod tick_events;
mod time;
mod timestep;
mod turn;

pub use action_snapshot::{ActionSnapshot, ButtonSnapshot};
pub use app::{App, AppSettings};
pub use input::InputCommands;
pub use phase::{Phase, PhaseHook};
pub use position::{Position, drawn_position};
pub use rng_stream::{RngStream, RngStreamName};
pub use tick_events::TickEvents;
pub use time::{FrameTime, SimulationTime};
pub use timestep::{FixedTimestep, FrameSteps};
pub use turn::{Turn, TurnOutOfRange};
