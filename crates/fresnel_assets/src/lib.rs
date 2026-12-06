//! Assets of the Fresnel engine: loaded from files in the background, on the job system, and
//! referenced by handles.
//!
//! [`Assets`] loads the files of a root folder. [`Assets::load`] returns a [`Handle`] right away:
//! the file is read on a thread of its own and decoded on `fresnel_jobs`, and
//! [`Assets::update`], called once per frame, stores the assets loaded meanwhile. A handle can be
//! copied and stored in components; [`Assets::state`] says whether its asset is loading, loaded
//! or failed, and [`Assets::get`] gives the asset once it is loaded.
//!
//! The first kinds of asset are the [`Image`], read from PNG files by the [`ImageLoader`], and
//! the [`DepthMap`] of a sprite, read from 16-bit grey PNG files by the [`DepthMapLoader`]. Other
//! crates add their own kinds with the [`Asset`] and [`AssetLoader`] traits.
//!
//! A handle is written to the formats of the ECS as the path of its asset, within
//! [`Assets::writing`], and read back as the handle of that path, loaded through
//! [`Assets::reading`]: a component that holds one can be saved and written to a scene.
//!
//! With the `hot_reload` feature, during development, an asset whose file changes is loaded
//! again, and its handles give the new version: [`Assets::reloaded`] lists the assets loaded
//! again, so that the crates that keep a copy of one can update it. Shipped builds leave the
//! feature off, and [`AssetConfig::hot_reload`] turns it off at run time.
//!
//! The reads and the decodes show up in Tracy through `fresnel_profile`, and the failures are
//! logged through `fresnel_log`. How to use the assets from engine code is described in
//! `docs/engine/procedures/assets.md`.
//!
//! # Examples
//!
//! ```no_run
//! use std::sync::Arc;
//!
//! use fresnel_assets::{AssetConfig, Assets, Image, LoadState};
//! use fresnel_jobs::{JobConfig, JobSystem};
//!
//! let jobs = Arc::new(JobSystem::new(JobConfig::default())?);
//! let mut assets = Assets::new(jobs, AssetConfig::new("assets"))?;
//! let hero = assets.load::<Image>("sprites/hero.png");
//! while assets.state(hero) == LoadState::Loading {
//!     // A frame of the game, which draws something else meanwhile.
//!     assets.update();
//! }
//! if let Some(image) = assets.get(hero) {
//!     println!("the hero is {}×{} pixels", image.width(), image.height());
//! }
//! # Ok::<(), std::io::Error>(())
//! ```

mod assets;
mod depth_map;
mod handle;
#[cfg(feature = "hot_reload")]
mod hot_reload;
mod image;
mod loader;
mod serialise;

pub use assets::{AssetConfig, Assets, LoadState};
pub use depth_map::{DepthMap, DepthMapError, DepthMapLoader};
pub use handle::Handle;
pub use image::{Image, ImageError, ImageLoader};
pub use loader::{Asset, AssetLoader, LoadError};
