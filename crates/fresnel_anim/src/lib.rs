//! Sprite animation of the Fresnel engine: frames of a sprite sheet, played on a sprite.
//!
//! - An [`Animation`] is an asset, read from an animation file by the [`AnimationLoader`]: the
//!   path of its sprite sheet, and of its depth sheet if it has one, the size of its frames, how
//!   many frames and directions the sheet holds, how long each frame lasts, and whether it loops
//!   or plays once. The sheet is a grid, one row per direction and one column per frame, and the
//!   depth sheet holds the depth map of each frame at the same place. Editing the file reloads it.
//! - An [`Animator`] is a component that plays an animation on the
//!   [`Sprite`](fresnel_render::Sprite) of its entity, in the direction the entity faces: its
//!   image, its region and, with a depth sheet, its depth map. A system switches it to another
//!   animation with [`Animator::play`].
//! - [`play_animations`] advances the animators and shows their frame, once per frame: the
//!   engine runs it in the frame schedule.
//!
//! How to animate sprites from engine and game code is described in
//! `docs/engine/procedures/anim.md`.
//!
//! # Examples
//!
//! ```no_run
//! use std::sync::Arc;
//! use std::time::Duration;
//!
//! use fresnel_anim::{Animation, AnimationLoader, Animator, play_animations};
//! use fresnel_assets::{AssetConfig, Assets, Image};
//! use fresnel_ecs::World;
//! use fresnel_jobs::{JobConfig, JobSystem};
//! use fresnel_math::{Vec2, WorldPos};
//! use fresnel_render::Sprite;
//!
//! let jobs = Arc::new(JobSystem::new(JobConfig::default())?);
//! let mut assets = Assets::new(jobs, AssetConfig::new("assets"))?;
//! assets.register_loader(AnimationLoader);
//!
//! let mut world = World::new();
//! let idle = assets.load::<Animation>("hero/idle.anim");
//! // Shown until the animation and its sheet are loaded.
//! let standing = assets.load::<Image>("hero/standing.png");
//! world.spawn((
//!     Sprite::new(standing, WorldPos::ZERO).with_anchor(Vec2::new(0.5, 1.0)),
//!     Animator::new(idle),
//! ));
//!
//! // Each frame:
//! assets.update();
//! let delta = Duration::from_millis(16);
//! play_animations(world.query::<(&mut Animator, &mut Sprite)>(), &mut assets, delta);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod animation;
mod animator;

pub use crate::animation::{
    ANIMATION_EXTENSION, Animation, AnimationError, AnimationLoader, PlayMode,
};
pub use crate::animator::{Animator, play_animations};
