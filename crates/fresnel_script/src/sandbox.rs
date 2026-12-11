//! The scripts' virtual machine, sandboxed: only Luau's pure libraries and what the engine gives scripts.

use fresnel_assets::VirtualPath;
use mlua::chunk::ChunkMode;
use mlua::{Function, Lua, LuaOptions, StdLib, Table, Variadic};

use crate::api::{RegisteredGlobals, RunContext, replace_transcendental_functions, set_globals};
use crate::failure::location;
use crate::modules::{ContentRequirer, SharedModuleCode};
use crate::side::Side;

/// What Luau's chunk names start with when they name a file: `@scripts/hole.luau`. Error messages and tracebacks
/// show the path without it.
pub(crate) const CHUNK_NAME_PREFIX: &str = "@";
/// How much memory the scripts of a game may use together, in bytes: past it, the allocation that would cross it
/// fails with an error in the script that asked for it, rather than exhausting the machine's memory.
const MEMORY_LIMIT_BYTES: usize = 64 * 1024 * 1024;
/// Luau's libraries scripts get: those that compute, without reaching the system. Left out: `os` (the clock and
/// the date, which a deterministic simulation must not read) and `debug` (inspects and alters other functions).
const LIBRARIES: [StdLib; 8] = [
    StdLib::COROUTINE,
    StdLib::TABLE,
    StdLib::STRING,
    StdLib::UTF8,
    StdLib::BIT,
    StdLib::MATH,
    StdLib::BUFFER,
    StdLib::VECTOR,
];
/// Global functions removed from Luau's base library: `loadstring` compiles code outside the content, and
/// `getfenv` and `setfenv` reach other scripts' globals (and slow every script down once used).
const REMOVED_GLOBALS: [&str; 3] = ["loadstring", "getfenv", "setfenv"];
/// Separator of the values `print` writes on one line, as Lua's own `print` does.
const PRINT_SEPARATOR: &str = "\t";

/// A sandboxed virtual machine for the scripts of side `S` of a game, whose `math.random` starts from `seed`, and
/// whose `require` reads modules from `code`.
///
/// Scripts see Luau's pure libraries (`math`, `string`, `table`, `buffer`, `vector`, `bit32`, `utf8`,
/// `coroutine`), the engine's API ([`set_globals`], and the components' and libraries' globals, [`RegisteredGlobals`]), and:
/// - `print`, which writes to the engine's log, with the script's path and line;
/// - `require`, which reads other scripts from the game's content ([`ContentRequirer`]);
/// - `math.random`, seeded from the game's seed: the same seed gives the same numbers. `math.randomseed` is
///   removed, so that no script reseeds the others' numbers;
/// - `math.sin` and Luau's other transcendental functions, replaced by deterministic ones.
///
/// Built-in globals and libraries are read-only: a script cannot change what another one sees. Each script has
/// globals of its own ([`load_code`]).
///
/// # Errors
///
/// An error of the virtual machine if it cannot be set up, which only a lack of memory causes.
pub(crate) fn new_vm<S: Side>(seed: u64, code: SharedModuleCode) -> mlua::Result<Lua> {
    let libraries = LIBRARIES
        .into_iter()
        .fold(StdLib::NONE, |all, library| all | library);
    let lua = Lua::new_with(libraries, LuaOptions::new())?;
    let globals = lua.globals();
    for name in REMOVED_GLOBALS {
        globals.raw_remove(name)?;
    }
    globals.raw_set("print", lua.create_function(print)?)?;
    globals.raw_set(
        "require",
        lua.create_require_function(ContentRequirer::new(code))?,
    )?;
    seed_random(&lua, seed)?;
    replace_transcendental_functions(&lua)?;
    set_globals::<S>(&lua, &globals)?;
    lua.set_memory_limit(MEMORY_LIMIT_BYTES)?;
    lua.sandbox(true)?;
    // Created once Luau's globals are read-only, and written by the engine only: scripts' globals read it first.
    let components = lua.create_table()?;
    let lookup = lua.create_table()?;
    lookup.raw_set("__index", lua.globals())?;
    components.set_metatable(Some(lookup))?;
    lua.set_app_data(RegisteredGlobals::new(components));
    lua.set_app_data(RunContext::idle());
    Ok(lua)
}

/// The function of the script at `path`, compiled to `bytecode`: running it runs the script's file, with globals
/// of its own, reading Luau's (read-only) when it has none of a name.
///
/// # Errors
///
/// An error of the virtual machine if the bytecode cannot be loaded, which only a lack of memory causes: the
/// compiler made it.
pub(crate) fn load_code(lua: &Lua, path: &VirtualPath, bytecode: &[u8]) -> mlua::Result<Function> {
    lua.load(bytecode)
        .set_name(format!("{CHUNK_NAME_PREFIX}{path}"))
        .set_mode(ChunkMode::Binary)
        .set_environment(script_globals(lua)?)
        .into_function()
}

/// Globals of a script's own: names it sets stay in them, names it reads and never set come from the components'
/// globals, then Luau's.
fn script_globals(lua: &Lua) -> mlua::Result<Table> {
    let globals = lua.create_table()?;
    let lookup = lua.create_table()?;
    let components = lua
        .app_data_ref::<RegisteredGlobals>()
        .map(|components| components.table.clone())
        .expect("the virtual machine is made with its registered globals");
    lookup.raw_set("__index", components)?;
    globals.set_metatable(Some(lookup))?;
    // Lets Luau resolve its libraries' functions once per script rather than at each use, as it does for the
    // globals of a sandboxed thread: they cannot change, being read-only.
    globals.set_safeenv(true);
    Ok(globals)
}

/// `print(...)`: writes its arguments, converted as `tostring` does, to the engine's log at the info level, after
/// the script's path and line.
fn print(lua: &Lua, values: Variadic<mlua::Value>) -> mlua::Result<()> {
    let texts = values
        .iter()
        .map(mlua::Value::to_string)
        .collect::<mlua::Result<Vec<_>>>()?;
    fresnel_core::info!("{}: {}", location(lua), texts.join(PRINT_SEPARATOR));
    Ok(())
}

/// Seeds `math.random` with `seed`, then removes `math.randomseed`.
fn seed_random(lua: &Lua, seed: u64) -> mlua::Result<()> {
    let math: Table = lua.globals().raw_get("math")?;
    let randomseed: Function = math.raw_get("randomseed")?;
    // Luau seeds with a 32-bit integer: both halves of `seed` folded together, so that every bit counts.
    let [low, high] = [seed, seed >> u32::BITS].map(|half| half as u32);
    randomseed.call::<()>(i32::from_ne_bytes((low ^ high).to_ne_bytes()))?;
    math.raw_remove("randomseed")
}

#[cfg(test)]
mod tests {
    use crate::test_support::{SEED, run, run_failure, seeded_vm_with, vm_with};

    /// The value of the expression `expression`, evaluated by a script, as `tostring` writes it.
    fn evaluate(expression: &str) -> String {
        let vm = vm_with(&[(
            "scripts/probe.luau",
            &format!("return {{ value = tostring({expression}) }}"),
        )]);
        run(&vm, "scripts/probe.luau")
            .get("value")
            .expect("the probe returns its value")
    }

    #[test]
    fn scripts_reach_neither_the_system_nor_other_code() {
        for name in [
            "os",
            "io",
            "debug",
            "package",
            "dofile",
            "load",
            "loadstring",
            "getfenv",
            "setfenv",
            "math.randomseed",
        ] {
            assert_eq!(evaluate(name), "nil", "{name}");
        }
    }

    #[test]
    fn scripts_get_luau_pure_libraries() {
        for name in [
            "math.floor",
            "string.format",
            "table.insert",
            "buffer.create",
            "vector.create",
            "bit32.band",
            "utf8.char",
            "coroutine.wrap",
            "print",
            "require",
        ] {
            assert!(evaluate(name).starts_with("function"), "{name}");
        }
    }

    #[test]
    fn built_in_libraries_are_read_only() {
        let vm = vm_with(&[("scripts/vandal.luau", "math.floor = nil\nreturn {}")]);
        let message = run_failure(&vm, "scripts/vandal.luau");
        assert!(message.starts_with("scripts/vandal.luau:1: "), "{message}");
        assert!(message.contains("readonly"), "{message}");
    }

    #[test]
    fn each_script_has_globals_of_its_own() {
        let vm = vm_with(&[
            ("scripts/writer.luau", "shared_name = 1\nreturn {}"),
            ("scripts/reader.luau", "return { value = shared_name }"),
        ]);
        run(&vm, "scripts/writer.luau");
        let value: Option<i64> = run(&vm, "scripts/reader.luau")
            .get("value")
            .expect("a table field");
        assert_eq!(value, None);
    }

    #[test]
    fn random_numbers_follow_the_seed() {
        let draws = |seed| {
            let vm = seeded_vm_with(
                seed,
                &[(
                    "scripts/dice.luau",
                    "return { value = `{math.random(1000)} {math.random(1000)} {math.random()}` }",
                )],
            );
            run(&vm, "scripts/dice.luau")
                .get::<String>("value")
                .expect("the dice return their values")
        };
        assert_eq!(draws(SEED), draws(SEED));
        assert_ne!(draws(SEED), draws(SEED + 1));
    }

    #[test]
    fn scripts_share_a_memory_limit() {
        let vm = vm_with(&[(
            "scripts/greedy.luau",
            "local parts = {}\nfor i = 1, 1000 do parts[i] = string.rep(\"x\", 1024 * 1024) .. i end\nreturn {}",
        )]);
        let message = run_failure(&vm, "scripts/greedy.luau");
        assert!(message.starts_with("out of memory"), "{message}");
    }
}
