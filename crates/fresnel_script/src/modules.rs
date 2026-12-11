//! `require` between scripts: Luau's require-by-string, resolved in the game's content.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fresnel_assets::VirtualPath;
use mlua::luau::{NavigateError, Require};
use mlua::{Function, Lua};

use crate::sandbox::{CHUNK_NAME_PREFIX, load_code};

/// Extension of script files, which `require` leaves out: `require("./format")` reads `format.luau`.
pub(crate) const SCRIPT_EXTENSION: &str = ".luau";
/// Separator of the names of a virtual path.
const SEPARATOR: char = '/';

/// The compiled code of every script loaded, by path, shared between the scripts and their `require` function.
#[derive(Debug, Default)]
pub(crate) struct ModuleCode {
    code: HashMap<VirtualPath, Arc<[u8]>>,
    /// Changes each time a module changes, so that `require` loads modules again rather than return those it
    /// loaded before: it is part of the key each module is cached under.
    generation: u32,
    /// The modules required while they were not loaded yet, for the scripts to load.
    wanted: Vec<VirtualPath>,
}

impl ModuleCode {
    /// The code of the script at `path`, if it is loaded.
    pub(crate) fn get(&self, path: &VirtualPath) -> Option<&Arc<[u8]>> {
        self.code.get(path)
    }

    /// Whether the code of the script at `path` is known.
    pub(crate) fn contains(&self, path: &VirtualPath) -> bool {
        self.code.contains_key(path)
    }

    /// Sets the code of the script at `path`, which just loaded or changed.
    pub(crate) fn insert(&mut self, path: VirtualPath, bytecode: Arc<[u8]>) {
        self.code.insert(path, bytecode);
    }

    /// Makes `require` load every module again.
    pub(crate) fn forget_loaded_modules(&mut self) {
        self.generation = self.generation.wrapping_add(1);
    }

    /// Takes the modules required while not loaded, since the previous call.
    pub(crate) fn take_wanted(&mut self) -> Vec<VirtualPath> {
        std::mem::take(&mut self.wanted)
    }
}

/// [`ModuleCode`] behind the lock that lets the `require` function, which the virtual machine owns, share it.
/// Only the simulation's scripts system takes the lock, once per script call at most: it is never contended.
pub(crate) type SharedModuleCode = Arc<Mutex<ModuleCode>>;

/// Locks `code`. A panic while it was locked left nothing half-written: each change is a single insertion.
pub(crate) fn lock(code: &SharedModuleCode) -> MutexGuard<'_, ModuleCode> {
    code.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Luau's require-by-string ([`Require`]) over the game's content: `require("./format")` from
/// `scripts/hole.luau` gives the module of `scripts/format.luau`, and `../` goes up a directory.
///
/// Paths are resolved by their names alone, without looking at the content: the module's file is then loaded like
/// any script, and a missing one reported like any missing asset. Aliases (`@name/...`), `.luaurc` configuration
/// files and `init.luau` directory modules are not supported.
#[derive(Debug)]
pub(crate) struct ContentRequirer {
    code: SharedModuleCode,
    /// The names, from the root, of the file or directory navigation stands at.
    names: Vec<String>,
}

impl ContentRequirer {
    pub(crate) fn new(code: SharedModuleCode) -> Self {
        Self {
            code,
            names: Vec::new(),
        }
    }

    /// The file of the module navigation stands at, as `require` names it.
    fn module_text(&self) -> String {
        let mut text = self.names.join(&SEPARATOR.to_string());
        text.push_str(SCRIPT_EXTENSION);
        text
    }
}

impl Require for ContentRequirer {
    fn is_require_allowed(&self, chunk_name: &str) -> bool {
        chunk_name.starts_with(CHUNK_NAME_PREFIX)
    }

    fn reset(&mut self, chunk_name: &str) -> Result<(), NavigateError> {
        let path = chunk_name
            .strip_prefix(CHUNK_NAME_PREFIX)
            .ok_or(NavigateError::NotFound)?;
        self.names = path.split(SEPARATOR).map(str::to_owned).collect();
        Ok(())
    }

    fn jump_to_alias(&mut self, _path: &str) -> Result<(), NavigateError> {
        Err(NavigateError::NotFound)
    }

    fn to_parent(&mut self) -> Result<(), NavigateError> {
        self.names.pop().map(drop).ok_or(NavigateError::NotFound)
    }

    fn to_child(&mut self, name: &str) -> Result<(), NavigateError> {
        self.names.push(name.to_owned());
        Ok(())
    }

    fn has_module(&self) -> bool {
        !self.names.is_empty()
    }

    fn cache_key(&self) -> String {
        format!("{}#{}", self.module_text(), lock(&self.code).generation)
    }

    fn has_config(&self) -> bool {
        false
    }

    fn config(&self) -> std::io::Result<Vec<u8>> {
        Err(std::io::ErrorKind::NotFound.into())
    }

    fn loader(&self, lua: &Lua) -> mlua::Result<Function> {
        let text = self.module_text();
        let path = VirtualPath::new(text.as_str())
            .map_err(|error| mlua::Error::runtime(format!("cannot require `{text}`: {error}")))?;
        let mut code = lock(&self.code);
        match code.get(&path) {
            Some(bytecode) => load_code(lua, &path, bytecode),
            None => {
                let error = mlua::Error::runtime(format!("`{path}` is not loaded"));
                code.wanted.push(path);
                Err(error)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::test_support::{path, run, vm_with};
    use crate::vm::RunFailure;

    /// Scripts requiring modules beside them and in another directory.
    const SCRIPTS: [(&str, &str); 4] = [
        (
            "scripts/game/hole.luau",
            "local format = require(\"./format\")\nlocal util = require(\"../shared/util\")\nreturn { value = format.name .. util.name, same = require(\"./format\") == format }",
        ),
        ("scripts/game/format.luau", "return { name = \"format\" }"),
        ("scripts/shared/util.luau", "return { name = \"util\" }"),
        ("scripts/lost.luau", "return require(\"./missing\")"),
    ];

    #[test]
    fn modules_are_found_from_the_requiring_file() {
        let vm = vm_with(&SCRIPTS);
        let hole = run(&vm, "scripts/game/hole.luau");
        assert_eq!(
            hole.get::<String>("value").ok().as_deref(),
            Some("formatutil")
        );
        assert_eq!(hole.get::<bool>("same").ok(), Some(true), "loaded once");
    }

    #[test]
    fn a_module_not_loaded_is_wanted() {
        let vm = vm_with(&SCRIPTS);
        match vm.run_file(&path("scripts/lost.luau")) {
            Err(RunFailure::Waiting(wanted)) => assert_eq!(wanted, [path("scripts/missing.luau")]),
            other => panic!("waits for its module: {other:?}"),
        }
    }

    #[test]
    fn forgotten_modules_load_again() {
        let vm = vm_with(&[
            ("scripts/a.luau", "return { module = require(\"./m\") }"),
            ("scripts/m.luau", "return {}"),
        ]);
        let module =
            |vm| -> mlua::Table { run(vm, "scripts/a.luau").get("module").expect("the module") };
        let first = module(&vm);
        assert_eq!(first, module(&vm), "cached");
        vm.code().forget_loaded_modules();
        assert_ne!(first, module(&vm), "loaded again");
    }
}
