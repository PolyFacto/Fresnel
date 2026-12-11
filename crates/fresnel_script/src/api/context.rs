//! The world, as the engine's functions reach it while scripts run.

use std::mem;
use std::sync::Arc;

use fresnel_ecs::World;
use mlua::Lua;

use crate::failure::location;
use crate::registry::ApiContents;

/// What the engine's functions reach during a run of the scripts, a value of the virtual machine's app data for
/// its whole life: the world, lent for the run, and what scripts see of it. Between runs, it holds an empty world.
///
/// The world is moved in, not borrowed: a component access is then one borrow of the app data, not a reference
/// to a Lua value checked and released, which cost several times more.
pub(crate) struct RunContext {
    world: World,
    api: Arc<ApiContents>,
    is_running: bool,
}

impl RunContext {
    /// The context of a virtual machine whose scripts are not running.
    pub(crate) fn idle() -> Self {
        Self {
            world: World::new(),
            api: Arc::default(),
            is_running: false,
        }
    }
}

/// The world lent to the scripts of a virtual machine for one run, and given back when dropped, even when a panic
/// unwinds through the run.
pub(crate) struct LentWorld<'a> {
    lua: &'a Lua,
    world: &'a mut World,
}

impl<'a> LentWorld<'a> {
    /// Lends `world` and `api` to the scripts of `lua` until the value is dropped.
    pub(crate) fn new(lua: &'a Lua, world: &'a mut World, api: Arc<ApiContents>) -> Self {
        let mut context = lua
            .app_data_mut::<RunContext>()
            .expect("every virtual machine has a run context");
        mem::swap(&mut context.world, world);
        context.api = api;
        context.is_running = true;
        drop(context);
        Self { lua, world }
    }
}

impl Drop for LentWorld<'_> {
    fn drop(&mut self) {
        // Borrowed only by the engine's functions, which never call a script back: free once the run returns.
        if let Ok(Some(mut context)) = self.lua.try_app_data_mut::<RunContext>() {
            mem::swap(&mut context.world, self.world);
            context.is_running = false;
        }
    }
}

/// Calls `change` with the world and the API of the running scripts; its error becomes the script's, at its
/// line. `change` must not call a script.
///
/// # Errors
///
/// The error of `change`, or an error if no run is going on, which only code kept from an earlier run (a
/// coroutine) reaches.
pub(crate) fn with_world<R>(
    lua: &Lua,
    change: impl FnOnce(&mut World, &ApiContents) -> Result<R, String>,
) -> mlua::Result<R> {
    let result = {
        let mut context = lua
            .app_data_mut::<RunContext>()
            .filter(|context| context.is_running)
            .ok_or_else(|| script_error(lua, "the world is reached only while the scripts run"))?;
        let RunContext { world, api, .. } = &mut *context;
        change(world, api)
    };
    result.map_err(|message| script_error(lua, &message))
}

/// Whether `entity` is alive in the world lent to the scripts of `lua`.
pub(crate) fn is_alive(lua: &Lua, entity: fresnel_ecs::Entity) -> bool {
    lua.app_data_ref::<RunContext>()
        .is_some_and(|context| context.world.is_alive(entity))
}

/// The error `message`, raised in the running script: at its path and line, as Luau's own errors are.
pub(crate) fn script_error(lua: &Lua, message: &str) -> mlua::Error {
    mlua::Error::runtime(format!("{}: {message}", location(lua)))
}
