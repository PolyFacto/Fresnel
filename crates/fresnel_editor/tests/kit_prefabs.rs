//! The test kit's prefabs (`fresnel_platform`'s `examples/minigolf_hole/content/prefabs`), which the engine's editor
//! places: each reads through the engine's components, and is written in the form the editor writes, so that a
//! prefab made again from what it places is the same file.

use std::fs;
use std::path::Path;

use fresnel_assets::SceneRegistry;
use fresnel_render::{AmbientLight, AnimatedSprite, PointLight};
use fresnel_script::Tags;

/// Where the kit's prefabs lie.
const PREFABS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../fresnel_platform/examples/minigolf_hole/content/prefabs"
);

#[test]
fn the_kit_s_prefabs_read_and_are_written_as_the_editor_writes_them() {
    let mut registry = SceneRegistry::new();
    fresnel_physics::register_scene_components(&mut registry);
    registry
        .register::<AnimatedSprite>()
        .register::<PointLight>()
        .register::<AmbientLight>()
        .register::<Tags>();
    let mut checked = 0;
    for entry in fs::read_dir(Path::new(PREFABS)).expect("the kit's prefabs are in the repository")
    {
        let path = entry.expect("a directory entry").path();
        let text = fs::read_to_string(&path).expect("a prefab is text");
        let entities = registry
            .read_entities(text.as_bytes())
            .unwrap_or_else(|problems| panic!("{}: {problems:?}", path.display()));
        assert!(!entities.is_empty(), "{}", path.display());
        let written = registry.write_entities(&entities).expect("written back");
        assert_eq!(written, text, "{}", path.display());
        checked += 1;
    }
    assert!(checked > 0);
}
