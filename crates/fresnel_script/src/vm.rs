//! The scripts' virtual machine, and every call into it: timed by the watchdog, measured by the profiler.

use std::sync::{Arc, Mutex, MutexGuard};

use fresnel_assets::VirtualPath;
use fresnel_core::{profile_count, profile_scope};
use mlua::{Function, IntoLuaMulti, Lua, Table, Value};

use crate::Error;
use crate::api::RegisteredGlobals;
use crate::failure::describe;
use crate::modules::{self, ModuleCode, SharedModuleCode};
use crate::registry::ApiContents;
use crate::sandbox::{load_code, new_vm};
use crate::side::Side;
use crate::watchdog::Watchdog;

/// The virtual machine running the scripts of a game, sandboxed ([`new_vm`]), with the code of the scripts loaded
/// so far and the watchdog that stops calls running too long.
#[derive(Debug)]
pub(crate) struct ScriptVm {
    /// Declared before `lua`, so that its thread stops before the virtual machine it interrupts is dropped.
    watchdog: Watchdog,
    lua: Lua,
    code: SharedModuleCode,
}

/// Why running a script's file gave no script.
#[derive(Debug)]
pub(crate) enum RunFailure {
    /// It requires modules that are not loaded yet, or failed to load.
    Waiting(Vec<VirtualPath>),
    /// It raised an error, or returned something else than a table of functions: the message, starting with the
    /// script's path and line.
    Failed(String),
}

impl ScriptVm {
    /// A virtual machine for the scripts of side `S`, whose `math.random` starts from `seed`.
    ///
    /// # Errors
    ///
    /// - [`Error::Vm`] if the virtual machine cannot be set up.
    /// - [`Error::Watchdog`] if the watchdog's thread cannot be started.
    pub(crate) fn new<S: Side>(seed: u64) -> Result<Self, Error> {
        let code = Arc::new(Mutex::new(ModuleCode::default()));
        let lua = new_vm::<S>(seed, Arc::clone(&code)).map_err(Error::Vm)?;
        Ok(Self {
            watchdog: Watchdog::new(&lua)?,
            lua,
            code,
        })
    }

    /// The code of the scripts loaded so far.
    pub(crate) fn code(&self) -> MutexGuard<'_, ModuleCode> {
        modules::lock(&self.code)
    }

    /// The virtual machine itself.
    pub(crate) fn lua(&self) -> &Lua {
        &self.lua
    }

    /// Sets the globals of the components `api` exposes, and of its libraries of side `side`, that are not set
    /// yet.
    ///
    /// # Errors
    ///
    /// An error of the virtual machine if it lacks memory.
    pub(crate) fn install(&self, api: &ApiContents, side: &str) -> mlua::Result<()> {
        let mut globals = self
            .lua
            .app_data_mut::<RegisteredGlobals>()
            .expect("the virtual machine is made with its registered globals");
        globals.install(&self.lua, api, side)
    }

    /// Runs the file of the script at `path`, whose code must be loaded, and returns the table of functions it
    /// returns.
    pub(crate) fn run_file(&self, path: &VirtualPath) -> Result<Table, RunFailure> {
        profile_scope!("script.run_file");
        let bytecode = {
            let mut code = self.code();
            // Left by a `require` called from a script's functions rather than its file: not this file's.
            code.take_wanted();
            code.get(path)
                .cloned()
                .expect("a script's file runs once its code is loaded")
        };
        let result = load_code(&self.lua, path, &bytecode).and_then(|file| {
            let _timed = self.watchdog.time_call();
            file.call::<Value>(())
        });
        let wanted = self.code().take_wanted();
        match result {
            Ok(Value::Table(functions)) => Ok(functions),
            Ok(_) => Err(RunFailure::Failed(format!(
                "{path}: does not return a table of its functions"
            ))),
            Err(_) if !wanted.is_empty() => Err(RunFailure::Waiting(wanted)),
            Err(error) => Err(RunFailure::Failed(describe(&error))),
        }
    }

    /// Calls `function` of a script with `arguments`: its state, and what else it is given.
    ///
    /// # Errors
    ///
    /// The error the script raised, or the watchdog's if it ran too long.
    pub(crate) fn call(
        &self,
        function: &Function,
        arguments: impl IntoLuaMulti,
    ) -> mlua::Result<()> {
        profile_scope!("script.call");
        profile_count!("script.calls", 1);
        let _timed = self.watchdog.time_call();
        function.call(arguments)
    }

    /// Bytes the scripts use, all together.
    pub(crate) fn used_memory(&self) -> usize {
        self.lua.used_memory()
    }
}

#[cfg(test)]
mod tests {
    use crate::test_support::{call, run, run_failure, vm_with};
    use crate::watchdog::CALL_TIME_LIMIT;

    #[test]
    fn a_script_file_returns_its_functions() {
        let vm = vm_with(&[(
            "scripts/counter.luau",
            "local counter = {}\nfunction counter.tick(state) state.ticks = (state.ticks or 0) + 1 end\nreturn counter",
        )]);
        let functions = run(&vm, "scripts/counter.luau");
        assert_eq!(call(&vm, &functions, "tick"), Ok(()));
    }

    #[test]
    fn a_runtime_error_names_the_script_and_its_line() {
        let vm = vm_with(&[(
            "scripts/broken.luau",
            "local broken = {}\nfunction broken.tick(state)\n    local missing = nil\n    return missing.field\nend\nreturn broken",
        )]);
        let functions = run(&vm, "scripts/broken.luau");
        let error = call(&vm, &functions, "tick").expect_err("indexing nil fails");
        assert!(error.starts_with("scripts/broken.luau:4: "), "{error}");
    }

    #[test]
    fn an_error_in_a_script_file_names_its_line() {
        let vm = vm_with(&[("scripts/broken.luau", "local x = 1\nerror(\"broken\")")]);
        let message = run_failure(&vm, "scripts/broken.luau");
        assert!(
            message.starts_with("scripts/broken.luau:2: broken"),
            "{message}"
        );
    }

    #[test]
    fn a_script_file_must_return_a_table() {
        let vm = vm_with(&[("scripts/number.luau", "return 3")]);
        let message = run_failure(&vm, "scripts/number.luau");
        assert!(message.contains("does not return a table"), "{message}");
    }

    #[test]
    fn an_endless_loop_is_stopped_at_its_line() {
        let vm = vm_with(&[(
            "scripts/endless.luau",
            "local endless = {}\nfunction endless.tick(state)\n    while true do end\nend\nfunction endless.other(state) end\nreturn endless",
        )]);
        let functions = run(&vm, "scripts/endless.luau");
        let error = call(&vm, &functions, "tick").expect_err("the loop is stopped");
        let expected = format!(
            "scripts/endless.luau:3: stopped after running longer than {} ms",
            CALL_TIME_LIMIT.as_millis()
        );
        assert!(error.starts_with(&expected), "{error}");
        assert_eq!(call(&vm, &functions, "other"), Ok(()), "later calls run");
    }

    #[test]
    fn an_endless_loop_catching_errors_is_stopped_too() {
        let vm = vm_with(&[(
            "scripts/stubborn.luau",
            "local stubborn = {}\nfunction stubborn.tick(state)\n    while true do pcall(function() while true do end end) end\nend\nreturn stubborn",
        )]);
        let functions = run(&vm, "scripts/stubborn.luau");
        assert!(call(&vm, &functions, "tick").is_err());
    }
}
