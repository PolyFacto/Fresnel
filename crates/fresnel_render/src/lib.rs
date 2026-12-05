//! Renderer of the Fresnel engine: draws the sprites of a world through its camera, with wgpu.
//!
//! A game starts one [`Renderer`] on its window, set up by a [`RenderConfig`]: the isometric
//! projection of its art and the reference resolution it is made for. Each frame,
//! [`Renderer::render`] draws the entities that have a [`Sprite`] through the entity that has
//! the [`Camera`].
//!
//! - A sprite draws an image of `fresnel_assets` at a world position, projected by the
//!   isometric projection of `fresnel_math`. It is placed on the grid, on a tile, or freely (see
//!   [`Placement`]). Its image is filtered, and drawn again in its new version when it is
//!   reloaded.
//! - The reference resolution, 1920×1080 by default, is scaled by the largest factor that fits
//!   the screen, and the remaining pixels show more of the world instead of black bars.
//! - The sprites are drawn back to front, in batches: the consecutive sprites that share an
//!   image are drawn by one draw call.
//!
//! How to draw from engine and game code is described in `docs/engine/procedures/render.md`.
//!
//! # Examples
//!
//! ```no_run
//! use std::sync::Arc;
//!
//! use fresnel_assets::{AssetConfig, Assets, Image};
//! use fresnel_ecs::World;
//! use fresnel_jobs::{JobConfig, JobSystem};
//! use fresnel_math::{IsoProjection, Vec2, WorldPos};
//! use fresnel_platform::{Event, Platform, WindowConfig};
//! use fresnel_render::{Camera, Placement, RenderConfig, Renderer, Sprite};
//!
//! let mut platform = Platform::new()?;
//! let window = platform.create_window(&WindowConfig::new("My game", 1280, 720))?;
//! let projection = IsoProjection::new(Vec2::new(128.0, 64.0), 64.0);
//! let mut renderer = Renderer::new(&window, RenderConfig::new(projection))?;
//!
//! let jobs = Arc::new(JobSystem::new(JobConfig::default())?);
//! let mut assets = Assets::new(jobs, AssetConfig::new("assets"))?;
//! let mut world = World::new();
//! world.spawn(Camera::new(WorldPos::ZERO));
//! world.spawn(Sprite::new(assets.load::<Image>("tile.png"), Placement::grid(0, 0, 0)));
//!
//! let mut events = Vec::new();
//! 'frame: loop {
//!     platform.poll_events(&mut events);
//!     for event in &events {
//!         match *event {
//!             Event::Quit | Event::CloseRequested { .. } => break 'frame,
//!             Event::Resized { width, height, .. } => renderer.resize(width, height),
//!             _ => {}
//!         }
//!     }
//!     assets.update();
//!     renderer.render(&mut world, &assets);
//! }
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod batch;
mod camera;
mod config;
mod error;
mod pass;
#[expect(
    unsafe_code,
    reason = "wgpu creates a surface on a window that cannot be sent to other threads only \
              through its raw handles"
)]
mod raw;
mod renderer;
mod sprite;
#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests;
mod textures;
mod view;

pub use crate::camera::Camera;
pub use crate::config::{DEFAULT_REFERENCE_SIZE, RenderConfig};
pub use crate::error::RenderError;
pub use crate::renderer::Renderer;
pub use crate::sprite::{Placement, Sprite};
