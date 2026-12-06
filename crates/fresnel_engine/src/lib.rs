//! The Fresnel engine, as games use it: the game loop, and the public API of its modules.
//!
//! A game depends on this crate only. An [`App`] opens the window, runs the setup of the game,
//! then the game loop, frame after frame:
//!
//! 1. it reads the events of the window, updates the assets, and spawns the [`Scenes`](scene::Scenes)
//!    whose files are loaded;
//! 2. it updates the [`Actions`] of the player, and starts the frame of the
//!    [`DebugDraw`](debug::DebugDraw), which forgets the lines of the previous one;
//! 3. it runs the tick schedule as many times as the elapsed time requires,
//!    [`TICK_RATE_HZ`](ecs::TICK_RATE_HZ) times per second: the simulation, which ends with the
//!    physics;
//! 4. it runs the frame schedule once: the presentation, which ends with the animation of the
//!    sprites and, in the development builds, the debug drawing of the shapes of the physics;
//! 5. it updates the [`Audio`](audio::Audio): it starts the sounds the systems played, and
//!    moves the listener and the sounds that follow entities;
//! 6. it draws the world, and the lines of the debug drawing over it.
//!
//! The simulation moves the [`Position`] of the entities one tick at a time; each frame draws
//! their sprites between the last two ticks, so that they move smoothly at any frame rate. The
//! [`SpatialIndex`] finds the entities near a point or inside an area: the game loop rebuilds it
//! from their positions at the start of each tick and of each frame. At the end of each tick,
//! the [`physics`] moves the bodies by their velocity and their gravity, stops them against each
//! other, lands them on the bodies under them, and fills the sensors.
//!
//! The [`Assets`](assets::Assets) are a resource of the world, which the systems read and load
//! from, and so are the [`Scenes`](scene::Scenes), which spawn the levels of the game from their
//! files, the [`Audio`](audio::Audio), which the systems of the frame schedule play sounds from,
//! and the [`DebugDraw`](debug::DebugDraw), which they draw lines in the world with, shown and
//! hidden by `F1` in the development builds, and left out of the release builds.
//!
//! The modules of the engine are re-exported under their own names: [`ecs`], [`input`],
//! [`render`], and so on. The [`prelude`] holds what most games use.
//!
//! How to make a game with the engine is described in `docs/engine/procedures/engine.md`.

mod animation;
mod app;
mod game_loop;
mod interpolation;
mod resources;
mod scenes;
mod shapes;
mod sound;
mod step;

pub use crate::app::{
    App, AppConfig, AppError, DEFAULT_ASSET_FOLDER, DEFAULT_LOG_FOLDER, DEFAULT_WINDOW_SIZE, Setup,
};
pub use crate::resources::{Actions, Exit, Time};
pub use fresnel_spatial::{Position, SpatialIndex};

pub use fresnel_anim as anim;
pub use fresnel_assets as assets;
pub use fresnel_audio as audio;
pub use fresnel_debug as debug;
pub use fresnel_ecs as ecs;
pub use fresnel_input as input;
pub use fresnel_jobs as jobs;
pub use fresnel_log as log;
pub use fresnel_math as math;
pub use fresnel_physics as physics;
pub use fresnel_platform as platform;
pub use fresnel_profile as profile;
pub use fresnel_render as render;
pub use fresnel_scene as scene;
pub use fresnel_spatial as spatial;
/// The traits a component or a resource implements to be written in scenes and saves, re-exported
/// so that a game depends on this crate only. Its derives name it with
/// `#[serde(crate = "fresnel_engine::serde")]` (see `docs/engine/procedures/engine.md`).
pub use serde;

/// What most games use, to import at once with `use fresnel_engine::prelude::*`.
pub mod prelude {
    pub use crate::anim::{Animation, Animator};
    pub use crate::assets::{Assets, Handle, Image};
    pub use crate::audio::{Audio, Group, PlaySound, Sound, SoundId, StreamedSound};
    pub use crate::debug::DebugDraw;
    pub use crate::ecs::{
        Component, Entity, Query, Res, ResMut, Resource, SerialiseMode, SnapshotMode,
        TICK_DURATION, World,
    };
    pub use crate::input::{
        Axis2dAction, Axis2dBinding, AxisAction, AxisBinding, ButtonAction, ButtonBinding, Stick,
    };
    pub use crate::math::{IsoProjection, Vec2, Vec3, WorldPos};
    pub use crate::physics::{Collider, Gravity, Sensor, Shape, Velocity};
    pub use crate::platform::{GamepadAxis, GamepadButton, Key, MouseButton};
    pub use crate::render::{
        Camera, Light, LightKind, Orientation, Placement, PostProcessVolume, Region, Sprite,
        VolumeShape,
    };
    pub use crate::scene::{Scene, SceneId, SceneState, Scenes};
    pub use crate::spatial::GroundRect;
    pub use crate::{Actions, App, AppConfig, Exit, Position, Setup, SpatialIndex, Time};
}
