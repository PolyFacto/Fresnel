//! The sprite demos' art, read from the PNG files of `examples/sprites/content` through the virtual file system:
//! an atlas of creatures, and a stone pillar (`sprites/pillar.png`). Edit the images, or replace them: they reload
//! while the demo runs with the `dev` feature. The content also holds the sprite demo's arena, a scene. The camera's angle comes from the demos' project settings, `examples/sprites/project.ron`.

use fresnel_assets::{Assets, Handle, ProjectSettings, VirtualFileSystem, VirtualPath};
use fresnel_core::math::Vec2;
use fresnel_render::{Texture, TextureRegion};

/// The demos' project settings, next to their content as in a game's repository.
const PROJECT_FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/sprites/project.ron");
/// The demos' content directory, mounted as the base layer.
const CONTENT_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/sprites/content");
/// The atlas of creatures: square cells side by side, one per creature.
pub const CREATURES: &str = "sprites/creatures.png";

/// Creatures in the atlas.
pub const CREATURE_KINDS: usize = 4;

/// The demos' project settings, from their file.
pub fn project() -> Result<ProjectSettings, fresnel_assets::Error> {
    ProjectSettings::load(PROJECT_FILE)
}

/// The demos' content: its directory, mounted as the base layer.
pub fn content() -> Result<VirtualFileSystem, fresnel_assets::Error> {
    let mut content = VirtualFileSystem::new();
    content.mount_directory("demo", CONTENT_DIR)?;
    Ok(content)
}

/// Starts loading the texture at `path` of `content`, in the background.
pub fn load(
    textures: &mut Assets<Texture>,
    content: &VirtualFileSystem,
    path: &str,
) -> Result<Handle<Texture>, fresnel_assets::Error> {
    Ok(textures.load(content, &VirtualPath::new(path)?))
}

/// The region of the creature `kind` in the atlas.
pub fn creature_region(kind: usize) -> TextureRegion {
    let cell_width = 1.0 / CREATURE_KINDS as f32;
    TextureRegion {
        min: Vec2::new(kind as f32 * cell_width, 0.0),
        max: Vec2::new((kind + 1) as f32 * cell_width, 1.0),
    }
}
