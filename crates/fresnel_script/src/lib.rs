//! Luau scripting of the Fresnel engine: gameplay scripts read from the game's content, run at each tick of the
//! simulation in a sandbox, and reloaded while the game runs.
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
//! # Ok(())
//! # }
//! ```
//!
//! A script is a `.luau` file returning a table of its functions, all optional:
//!
//! ```lua
//! local format = require("./format") -- scripts/format.luau
//!
//! local hole = {}
//!
//! function hole.start(state) -- once, before the first tick
//!     state.strokes = 0
//! end
//!
//! function hole.tick(state) -- at each tick of the simulation
//!     state.strokes += 1
//! end
//!
//! return hole
//! ```
//!
//! `state` is the script's own table, kept from one tick to the next and when the script reloads.
//!
//! # Sandbox
//!
//! Scripts see Luau's pure libraries, `print` (to the engine's log), `require` (other scripts of the content) and
//! a `math.random` seeded from the game's seed: no file, system, network or clock. A call into a script that runs
//! longer than a quarter of a second is stopped, and the scripts of a game share a memory limit.
//!
//! # Errors and hot reload
//!
//! Errors are logged with the script's path and line, and the game runs on. A file that fails to compile keeps its
//! previous version; a script whose function raises an error stops, until its file, or a module it requires,
//! changes. With hot reload (the `dev` feature), a saved script runs its file again, its `state` kept, without
//! running `start` again.
//!
//! # Features
//!
//! - `dev`: hot reload, through `fresnel_assets`' file watching.
//! - `profiling`: a zone around each call into a script and each run of a script's file, and counters of the calls,
//!   the scripts and their memory, through `fresnel_core`'s profiling.
//!
//! Design notes: `docs/architecture/scripting.md`.

#![forbid(unsafe_code)]

mod error;
mod failure;
mod files;
mod modules;
mod running;
mod sandbox;
mod script;
mod scripts;
mod system;
#[cfg(test)]
mod test_support;
mod vm;
mod watchdog;

pub use error::Error;
pub use script::{Script, ScriptProblem};
pub use scripts::{ScriptStatus, Scripts};
pub use system::add_script;
