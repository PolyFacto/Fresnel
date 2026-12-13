//! Assets of the Fresnel engine: game content, read through a **layered virtual file system** and loaded in the
//! background.
//!
//! Content is never read from the disk directly. A [`VirtualFileSystem`] mounts **layers**, directories on disk,
//! in order: the game's content is the base layer, and each later layer (a mod, ADR 0013) adds files or overrides
//! those of the layers below. Files are named by a [`VirtualPath`], spelled the same way on every platform.
//!
//! ```no_run
//! use fresnel_assets::{VirtualFileSystem, VirtualPath};
//!
//! # fn main() -> Result<(), fresnel_assets::Error> {
//! let mut content = VirtualFileSystem::new();
//! content.mount_directory("base", "content")?;
//! content.mount_directory("mod: better swords", "mods/better_swords")?;
//!
//! // Read from the mod if it holds the file, from the game's content otherwise.
//! let sword = content.read(&VirtualPath::new("items/sword.ron")?)?;
//! for entry in content.list(&VirtualPath::new("items")?)? {
//!     fresnel_core::info!("{}: {:?}", entry.path, entry.kind);
//! }
//! # let _ = sword;
//! # Ok(())
//! # }
//! ```
//!
//! A path must match a file's name exactly, case included, on every platform: content that works on Windows
//! works on Linux. Each layer is indexed when it is mounted, so existence tests and listings never touch the disk.
//!
//! # Loading
//!
//! Each type of asset implements [`Asset`], its loader, and lives in an [`Assets`] resource of the world, which
//! names each asset by a typed [`Handle`]. [`Assets::load`] returns at once: the file is read and decoded on the
//! job system, and its [`LoadState`] goes from loading to ready (or failed, with an error logged naming its path)
//! in the [`update_assets`] system of a later frame. A path asked for twice is loaded once.
//!
//! # Hot reload
//!
//! In development builds (`dev` feature), a `ContentWatcher` resource watches the layers' directories. After each
//! burst of changes it scans them again (`VirtualFileSystem::refresh`), and the assets of the files that changed,
//! or appeared, reload in the background: their handles stay valid, and a failed reload keeps the previous version.
//!
//! # Project settings
//!
//! [`ProjectSettings::load`] reads a game's `project.ron`: the camera angle, the directions each sprite is rendered
//! from and the sprites' pixels per meter, which the engine and the asset tools must agree on. The file lies next
//! to the game's content, not in it: mods cannot change it. [`ProjectFile`] holds the settings as the file writes
//! them, angles in degrees: the editor's panel edits them, checks each [`Setting`] as loading does, and saves them
//! back as the file is written by hand.
//!
//! [`PackSettings`] are one sprite's own: `<model>.pack.ron`, next to its Blender model, overriding its directions,
//! its mipmap levels, the layers kept uncompressed (ADR 0072) and how the model casts its shadows
//! ([`ShadowCasting`], ADR 0073). Both files are [`SettingsFile`]s, read, checked
//! and saved alike.
//!
//! # Sprites
//!
//! [`PackedSprite`] describes an enriched sprite packed into atlases by `fresnel_tools pack`: the atlas pages,
//! one [`GpuImage`] file (`.ftex`, block-compressed) per [`SpriteLayer`] and page, and where each frame of each
//! animation and direction lies in them, with its anchor. It is an [`Asset`]: loading one reads its description
//! and checks it, refusing it with a [`SpriteProblem`]; the renderer then loads its pages.
//!
//! # Collision
//!
//! [`CollisionMesh`] is a model's collision geometry, exported from Blender by `fresnel_tools render` next to its
//! sprite: triangles in the model's space, each made of one of the game's [`Surfaces`]. It is an [`Asset`], read
//! from its `.fcol` file and checked, refused with a [`CollisionProblem`]. The game's surfaces are listed in a
//! data file of its content, which the tools check every model against.
//!
//! # Shadows
//!
//! [`ShadowMesh`] is a static model's shadow geometry, exported by `fresnel_tools render` and carried next to its
//! packed sprite: the triangles of what is rendered and collides, which the renderer draws into its shadow maps.
//! It is an [`Asset`], read from its `.fshm` file and checked, refused with a [`ShadowMeshProblem`].
//!
//! # Features
//!
//! - `dev`: hot reload, through `notify`. Release builds leave it off: shipped games never reload.
//! - `profiling`: mount, read, refresh and load zones, and the bytes read, assets loaded, assets failed and
//!   loading time counters, through `fresnel_core`'s profiling.
//!
//! Design notes: `docs/architecture/assets.md`.

#![forbid(unsafe_code)]

mod asset;
mod assets;
mod binary;
#[cfg(feature = "dev")]
mod burst;
mod collision;
mod error;
mod file;
mod file_system;
mod gpu_image;
mod handle;
mod index;
mod layer;
mod load;
mod pack_settings;
mod path;
mod project;
mod report;
mod ron_syntax;
mod scene;
mod settings_file;
mod shadow_casting;
mod shadow_mesh;
mod sprite;
mod surfaces;
mod value_range;
#[cfg(feature = "dev")]
mod watch;

pub use asset::Asset;
pub use assets::{Assets, StoreId, load_asset, update_assets};
pub use collision::{CollisionMesh, CollisionProblem, CollisionTriangle};
pub use error::Error;
pub use file::VirtualFile;
pub use file_system::{DirEntry, EntryKind, VirtualFileSystem};
pub use gpu_image::{
    BLOCK_SIDE_PX, GpuImage, GpuImageFormat, GpuImageProblem, MAX_LEVELS, Storage,
};
pub use handle::{Handle, LoadState};
pub use pack_settings::{PackSetting, PackSettings};
pub use path::{PathRule, VirtualPath};
pub use project::{CAMERA_ELEVATION_RANGE_DEG, ProjectFile, ProjectSettings, Setting};
pub use ron_syntax::{RonProblem, decode_ron};
pub use scene::{
    BlankForm, ComponentProblem, EntityValues, Number, SaveProblem, Scene, SceneComponent,
    SceneLoadContext, SceneProblem, SceneRegistry, SceneSaveContext, SceneSpawner, SceneValue,
    Shape, ValueStep, despawn_scene, despawn_scene_entity, remove_component, save_scene,
    saved_degrees, set_component, spawn_scene_entity, spawn_scenes,
};
pub use settings_file::{FileSetting, SettingsFile, SettingsProblem, simplified_path};
pub use shadow_casting::ShadowCasting;
pub use shadow_mesh::{ShadowMesh, ShadowMeshProblem};
pub use sprite::{
    FrameLocation, PackedAnimation, PackedFrame, PackedSprite, SpriteLayer, SpriteProblem,
};
pub use surfaces::{SurfaceValues, Surfaces, SurfacesProblem};
pub use value_range::{OutOfRange, ValueRange, check_ranges};
#[cfg(feature = "dev")]
pub use watch::{ContentWatcher, watch_content};
