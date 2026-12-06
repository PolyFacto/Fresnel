//! Renderer of the Fresnel engine: draws the sprites of a world through its camera, lit by its
//! lights, its particles among them, and lines over them, with wgpu.
//!
//! A game starts one [`Renderer`] on its window, set up by a [`RenderConfig`]: the isometric
//! projection of its art and the reference resolution it is made for. Each frame,
//! [`Renderer::render`] draws the entities that have a [`Sprite`] through the entity that has
//! the [`Camera`].
//!
//! - A sprite draws an image of `fresnel_assets` at a world position, projected by the
//!   isometric projection of `fresnel_math`. It is placed on the grid, on a tile, or freely (see
//!   [`Placement`]). Its image is filtered, and drawn again in its new version when it is
//!   reloaded. It draws the whole image, or a [`Region`] of it, such as a frame of a sprite sheet,
//!   without the pixels around the region bleeding into it.
//! - The reference resolution, 1920×1080 by default, is scaled by the largest factor that fits
//!   the screen, and the remaining pixels show more of the world instead of black bars.
//! - The opaque pixels of the sprites are drawn with a depth buffer: the pixel in front hides the
//!   one behind it, whatever the order they are drawn in. The depth of each pixel follows the
//!   world position of its sprite and its [`Orientation`]: a flat sprite, such as a floor, lies
//!   on the ground, and an upright one, such as a character, stands on it. A sprite can also have
//!   a `DepthMap` of `fresnel_assets`, which adds its own depth to each pixel, so that a wall
//!   several tiles long hides what is behind it along its whole length: its encoding is
//!   [`DEPTH_MAP_ZERO`] and [`DEPTH_MAP_SAMPLES_PER_TILE`]. The semi-transparent pixels are then
//!   drawn in a second pass, back to front, blended over what is behind them.
//! - The sprites are lit by the metallic-roughness PBR model, from the [`AmbientLight`] of the
//!   world, a hemisphere of a sky and a ground colour. A sprite can have a normal map, the
//!   direction each pixel faces in the space of the camera (see [`normal_map_texel`]), and an ORM
//!   map, the ambient occlusion, the roughness and the metallic of each pixel, as in glTF (see
//!   [`DEFAULT_ORM`]). The opaque pixels are lit deferred, once per pixel of the screen, and the
//!   semi-transparent ones as they are drawn, by the same model.
//! - The smooth opaque pixels reflect what is around them on the screen, with screen-space
//!   reflections, as in Unreal and Unity: from each pixel, a ray reflected by its normal steps
//!   through the depth buffer, and the pixel reflects the lit image where the ray meets a surface,
//!   blurred by its roughness. Where the ray leaves the screen or meets nothing, the pixel fades
//!   back to the reflection of the ambient light. A frame without an ORM map reflects nothing,
//!   at no cost.
//! - The sprites are lit by the dynamic [`Light`]s of the world too: point lights, spots and
//!   directional lights, the kinds of glTF, Unity, Unreal and Godot, which shine from the
//!   position of their entity and fade with the square of the distance up to their reach. The
//!   point lights and the spots that reach the screen are found through the `SpatialIndex`, even
//!   those whose position is out of it ([`RenderConfig::light_reach`] says how far), and sorted
//!   into tiles of the screen, so that each pixel goes through the lights that may reach it only.
//! - The lights cast shadows, computed in screen space, unless they are set not to: from each
//!   pixel, a ray steps towards the light through the depth buffer, and the pixel is in shadow
//!   where the ray passes behind a surface. Only the opaque pixels on the screen cast shadows,
//!   and only as far as the ray goes.
//! - The sprites are drawn in batches: the consecutive sprites that share an image, a depth map,
//!   a normal map and an ORM map are drawn by one draw call.
//! - Only the sprites whose image covers part of the screen are drawn. When the world holds a
//!   `SpatialIndex` of `fresnel_spatial`, they are found through it, near the screen, without
//!   going through every sprite of the world: a sprite is then drawn only when its entity has a
//!   `Position`. [`RenderConfig::sprite_reach`] says how far an image may reach from its position.
//! - The sprites are drawn in HDR, then tonemapped to the screen by the Khronos PBR Neutral
//!   tonemapper: its toe removes the reflection the lighting adds to every surface, so that under
//!   the default ambient light the colours of the images are shown close to what they are, and
//!   the brightest ones are compressed, keeping their hue.
//! - The post-processing effects run on the HDR image, in this order: the [`Exposure`], the
//!   [`Bloom`], the [`ColorGrading`], the tonemapping, then the [`Vignette`]. Each one is turned
//!   off by its default settings, and then costs nothing. Their settings, a [`PostProcess`], come
//!   from the [`PostProcessVolume`]s of the world, as in Unity and Unreal: those that contain the
//!   point of the ground at the centre of the camera are blended by their priority, a global
//!   volume under local ones of a [`VolumeShape`], which fade out over their blend distance. The
//!   local volumes are found through the `SpatialIndex` ([`RenderConfig::volume_reach`] says how
//!   far).
//! - When the world holds [`Particles`], such as those the emitters of `fresnel_particles` write
//!   each frame, each of its [`ParticleGroup`]s is drawn in the transparency pass, as a whole,
//!   among the sprites, sorted by the depth of its position. A [`Particle`] is an image facing
//!   the camera, unlit, multiplied by its colour, which can be brighter than `1.0`; it is hidden
//!   by the opaque pixels in front of it, and blended over what is behind it as its group's
//!   [`Blend`] says: by its opacity, or added to it. The particles out of the screen are left
//!   out.
//!
//! - [`Line`]s between two world positions are drawn over the sprites, without depth, after the
//!   tonemapping, in their own colours, such as the debug drawing of `fresnel_debug`.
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
//!         if let Event::Quit | Event::CloseRequested { .. } = event {
//!             break 'frame;
//!         }
//!     }
//!     assets.update();
//!     renderer.render(&mut world, &assets, &[]);
//! }
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod ambient;
mod batch;
#[cfg(test)]
mod bench;
mod bloom;
mod camera;
mod config;
mod depth_map;
mod error;
mod frame;
mod hdr;
mod light;
mod lighting;
mod lights;
mod lines;
mod material;
mod particle_batch;
mod particles;
mod pass;
mod post;
#[expect(
    unsafe_code,
    reason = "wgpu creates a surface on a window that cannot be sent to other threads only \
              through its raw handles"
)]
mod raw;
mod reflections;
mod renderer;
mod sprite;
#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests;
mod textures;
mod view;
mod visible;
mod volume;

pub use crate::ambient::AmbientLight;
pub use crate::camera::Camera;
pub use crate::config::{
    DEFAULT_LIGHT_REACH, DEFAULT_REFERENCE_SIZE, DEFAULT_SPRITE_REACH, DEFAULT_VOLUME_REACH,
    RenderConfig,
};
pub use crate::depth_map::{
    DEPTH_MAP_SAMPLES_PER_TILE, DEPTH_MAP_ZERO, depth_map_sample, depth_map_tiles,
};
pub use crate::error::RenderError;
pub use crate::light::{Light, LightKind};
pub use crate::lines::{Line, MAX_LINES};
pub use crate::material::{DEFAULT_ORM, normal_map_texel, world_to_camera};
pub use crate::particle_batch::MAX_PARTICLES;
pub use crate::particles::{Blend, Particle, ParticleGroup, Particles};
pub use crate::post::{Bloom, ColorGrading, Exposure, PostProcess, Vignette};
pub use crate::renderer::Renderer;
pub use crate::sprite::{Orientation, Placement, Region, Sprite};
pub use crate::volume::{
    BloomOverrides, ColorGradingOverrides, ExposureOverrides, PostProcessVolume, VignetteOverrides,
    VolumeShape,
};
