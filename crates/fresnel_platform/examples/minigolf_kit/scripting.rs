//! The demo's scripts (docs/architecture/scripting.md, ADR 0060), in `content/scripts/`, editable while the demo runs:
//!
//! - `hole.luau` (simulation): counts the strokes (`on_ball_shot`), starts again when the ball goes back on the tee
//!   (T, read with `input`), and tells when a ball reaches the cup (`on_trigger_entered`);
//! - `orbs.luau` (simulation): spawns orbs and moves them around the hole at each tick; O adds one;
//! - `rain.luau` (simulation): B drops a rain of balls all over the hole, to hear many sounds at once;
//! - `look.luau` (presentation): gives the orbs and the rain's balls their light, and sets a lamp down where the
//!   ball stands on L;
//! - `sounds.luau` (presentation): the hole's sounds, played from the simulation's events and the balls' motion
//!   (`sounds.rs`);
//! - `cup_zone.luau` (presentation): attached to the cup's trigger zone in the hole's scene, lights the torches
//!   around the cup while a ball is in the zone, and dims them when none is.
//!
//! The type definitions of the scripts' API go to `target/minigolf_kit/fresnel.d.luau`, for luau-lsp.

use std::error::Error;
use std::fs;
use std::path::Path;

use fresnel_app::App;
use fresnel_assets::VirtualPath;
use fresnel_core::info;
use fresnel_input::{Bindings, ButtonAction, ButtonInput, KeyCode};

const HOLE_RULES: &str = "scripts/hole.luau";
const ORBS: &str = "scripts/orbs.luau";
const RAIN: &str = "scripts/rain.luau";
const LOOK: &str = "scripts/look.luau";
const SOUNDS: &str = "scripts/sounds.luau";
const ADD_ORB: ButtonAction = ButtonAction::new("demo.add_orb");
const LAMP: ButtonAction = ButtonAction::new("demo.lamp");
const RAIN_OF_BALLS: ButtonAction = ButtonAction::new("demo.rain");
/// Where the type definitions of the scripts' API are written.
const TYPE_DEFINITIONS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../target/minigolf_kit/fresnel.d.luau"
);

/// Binds the scripts' controls: O adds an orb, L sets a lamp down, B drops a rain of balls.
pub fn bind(bindings: &mut Bindings) {
    bindings.bind_button(ADD_ORB, ButtonInput::Key(KeyCode::KeyO));
    bindings.bind_button(LAMP, ButtonInput::Key(KeyCode::KeyL));
    bindings.bind_button(RAIN_OF_BALLS, ButtonInput::Key(KeyCode::KeyB));
}

/// Adds the demo's game scripts, after the ball, whose events they handle in the tick, and before the demo's own
/// stages.
pub fn add(app: &mut App) -> Result<(), Box<dyn Error>> {
    fresnel_script::add_script(app, &VirtualPath::new(HOLE_RULES)?)?;
    fresnel_script::add_script(app, &VirtualPath::new(ORBS)?)?;
    fresnel_script::add_script(app, &VirtualPath::new(RAIN)?)?;
    fresnel_script::add_presentation_script(app, &VirtualPath::new(LOOK)?)?;
    fresnel_script::add_presentation_script(app, &VirtualPath::new(SOUNDS)?)?;
    Ok(())
}

/// Writes the type definitions of what the app's scripts see, once every crate has made its components known:
/// the rendering does in `add_render_systems`, called here before the runner would.
pub fn write_type_definitions(app: &mut App) -> Result<(), Box<dyn Error>> {
    fresnel_render::add_render_systems(app);
    let path = Path::new(TYPE_DEFINITIONS);
    if let Some(directory) = path.parent() {
        fs::create_dir_all(directory)?;
    }
    fs::write(path, fresnel_script::type_definitions(app.world()))?;
    info!("the scripts' type definitions are in {}", path.display());
    Ok(())
}
