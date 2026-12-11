//! Luau scripting of the Fresnel engine: gameplay scripts read from the game's content, run in a sandbox at each
//! tick of the simulation or each frame of the presentation, given the game's entities, components and events
//! (ADR 0060), and reloaded while the game runs.
//!
//! ```no_run
//! use fresnel_app::{App, AppSettings};
//! use fresnel_assets::{VirtualFileSystem, VirtualPath};
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let mut app = App::new(AppSettings::new(42));
//! let mut content = VirtualFileSystem::new();
//! content.mount_directory("base", "content")?;
//! app.world_mut().insert_resource(content);
//! fresnel_script::add_script(&mut app, &VirtualPath::new("scripts/hole.luau")?)?;
//! fresnel_script::add_presentation_script(&mut app, &VirtualPath::new("scripts/look.luau")?)?;
//! # Ok(())
//! # }
//! ```
//!
//! A script is a `.luau` file returning a table of its functions, all optional:
//!
//! ```lua
//! local hole = {}
//!
//! function hole.start(state) -- once, before its first tick
//!     state.strokes = 0
//! end
//!
//! function hole.tick(state) -- at each tick of the simulation
//!     for _, torch in world.tagged("torch") do
//!         PointLight[torch].intensity_lm = 800
//!     end
//! end
//!
//! function hole.on_ball_shot(state, event) -- the event `ball_shot`
//!     state.strokes += 1
//! end
//!
//! return hole
//! ```
//!
//! `state` is the script's own table, kept from one tick to the next and when the script reloads. An entity runs a
//! script of its own with a [`Script`] (or [`PresentationScript`]) component.
//!
//! # The API
//!
//! Entities are numbers; each component a crate exposes ([`ScriptComponent`], [`register_component`]) is a global
//! indexed by entity (`Position[ball]`, `PointLight[torch].intensity_lm`); `world`, `scene`, `events`, `input`,
//! `time` and `script` are the engine's globals. Events ([`ScriptEvent`]) are handled by `on_<name>` functions;
//! engine crates report theirs with [`register_events`]. [`type_definitions`] writes the API's types for luau-lsp.
//!
//! # Sandbox and determinism
//!
//! Scripts see Luau's pure libraries, `print` (to the engine's log), `require` (other scripts of the content) and
//! a `math.random` seeded from the game's seed: no file, system, network or clock. `math`'s transcendental
//! functions give the same bits on every machine. A call into a script that runs longer than a quarter of a
//! second is stopped, and the scripts of each side share a memory limit.
//!
//! # Errors and hot reload
//!
//! Errors are logged with the script's path and line, and the game runs on. A file that fails to compile keeps its
//! previous version; a script whose function raises an error stops, until its file, or a module it requires,
//! changes. With hot reload (the `dev` feature), a saved script runs its file again, its `state` and the entities
//! it made kept, without running `start` again.
//!
//! # Features
//!
//! - `dev`: hot reload, through `fresnel_assets`' file watching.
//! - `profiling`: a zone around each run of a side's scripts, each call into a script and each run of a script's
//!   file, and counters of the calls, the scripts and their memory, through `fresnel_core`'s profiling.
//!
//! Design notes: `docs/architecture/scripting.md`.

#![forbid(unsafe_code)]

mod api;
mod code;
mod component;
mod error;
mod event;
mod failure;
mod files;
mod library;
mod modules;
mod position;
mod registry;
mod sandbox;
mod script;
mod scripts;
mod side;
mod system;
mod tags;
#[cfg(test)]
mod test_support;
mod types;
mod value;
mod vm;
mod watchdog;

pub use component::{ComponentDescription, ScriptComponent};
pub use error::Error;
pub use event::{EventSource, EventType, ScriptEvent, ScriptEvents};
pub use library::{Arguments, Library, LibraryFunction};
pub use registry::{ScriptApi, register_component, register_events, register_library};
pub use script::{ScriptFile, ScriptProblem};
pub use scripts::{ScriptStatus, Scripts};
pub use side::{
    AttachedScript, Clock, Presentation, PresentationRandom, PresentationScript, Script, Side,
    Simulation, SimulationRandom,
};
pub use system::{add_presentation_script, add_script, add_scripting};
pub use tags::Tags;
pub use types::type_definitions;
pub use value::{ScriptType, ScriptValue, entity_from_number, entity_number};
