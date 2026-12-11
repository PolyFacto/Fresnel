//! The type definitions of the scripts' API (docs/architecture/scripting.md#the-api), written for luau-lsp, which
//! checks and completes the demos' scripts in the editor.

use std::error::Error;
use std::fs;
use std::path::PathBuf;

use fresnel_app::App;
use fresnel_core::info;

/// Where the demos' outputs go: the workspace's `target` directory.
const TARGET_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target");
/// The definitions' file name, in the demo's directory under [`TARGET_DIR`].
const FILE_NAME: &str = "fresnel.d.luau";

/// Writes the type definitions of what the app's scripts see to `target/<demo>/fresnel.d.luau`, once every crate has
/// made its components known: the rendering does in `add_render_systems`, called here before the runner would.
pub fn write(app: &mut App, demo: &str) -> Result<(), Box<dyn Error>> {
    fresnel_render::add_render_systems(app);
    let directory = PathBuf::from(TARGET_DIR).join(demo);
    fs::create_dir_all(&directory)?;
    let path = directory.join(FILE_NAME);
    fs::write(&path, fresnel_script::type_definitions(app.world()))?;
    info!("the scripts' type definitions are in {}", path.display());
    Ok(())
}
