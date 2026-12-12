//! What the demos drawing the pipeline's test content share: the test model and the test scene, rendered in
//! Blender by `fresnel_tools` with the project settings next to this file, then packed into a content directory
//! (docs/asset-pipeline.md).

use std::error::Error;
use std::path::PathBuf;

use fresnel_assets::VirtualFileSystem;
use fresnel_core::error;

/// The project settings the test content is rendered with, and drawn at. Reached through the crates' directory, so
/// that the examples of another crate (the engine's editor) find it too.
pub const PROJECT_FILE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../fresnel_platform/examples/test_content/project.ron"
);

/// The content: the directory the command line gives (its first argument not starting with `--`, a flag), or
/// `default_directory`, where the demo's sprites are packed. `demo` names the demo's source, which explains how to
/// render and pack them, for the error logged when the directory is missing.
pub fn mount(default_directory: &str, demo: &str) -> Result<VirtualFileSystem, Box<dyn Error>> {
    let directory = std::env::args()
        .skip(1)
        .find(|arg| !arg.starts_with("--"))
        .map_or_else(|| PathBuf::from(default_directory), PathBuf::from);
    let mut content = VirtualFileSystem::new();
    if let Err(problem) = content.mount_directory("demo", &directory) {
        error!("{problem}: render and pack the sprites first, as `{demo}` explains");
        return Err(problem.into());
    }
    Ok(content)
}
