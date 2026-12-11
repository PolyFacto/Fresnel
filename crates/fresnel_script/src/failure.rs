//! What scripts report: where they stand, and why they failed, worded for the log.

use mlua::Lua;

/// Name Luau gives the source of functions written in Rust or C, which have no line.
const NATIVE_SOURCE: &str = "C";
/// Said when no script runs at all, which [`location`] is never asked in practice.
const UNKNOWN_LOCATION: &str = "?";

/// Where the innermost running script stands, as `path:line` (`scripts/hole.luau:12`), skipping the functions of
/// the engine it called: what an error raised from the engine reports, and what `print` writes.
pub(crate) fn location(lua: &Lua) -> String {
    (0..)
        .map_while(|level| {
            lua.inspect_stack(level, |frame| {
                let source = frame.source();
                (source.what != NATIVE_SOURCE)
                    .then(|| frame.current_line())
                    .flatten()
                    .map(|line| format!("{}:{line}", source.short_src.unwrap_or_default()))
            })
        })
        .flatten()
        .next()
        .unwrap_or_else(|| UNKNOWN_LOCATION.to_owned())
}

/// `error`, worded for the log: the message, which starts with the script's path and line, then the traceback.
pub(crate) fn describe(error: &mlua::Error) -> String {
    match error {
        mlua::Error::RuntimeError(message) => message.clone(),
        mlua::Error::CallbackError { traceback, cause } => {
            format!("{}\n{traceback}", describe(cause))
        }
        mlua::Error::MemoryError(message) => format!("out of memory: {message}"),
        mlua::Error::WithContext { context, cause } => format!("{context}: {}", describe(cause)),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_location_is_the_innermost_script_line() {
        let lua = Lua::new();
        let here = lua
            .create_function(|lua, ()| Ok(location(lua)))
            .expect("a function can be made");
        lua.globals()
            .set("here", here)
            .expect("a global can be set");
        let found: String = lua
            .load("local x = 1\nreturn here()")
            .set_name("@scripts/probe.luau")
            .eval()
            .expect("the probe runs");
        assert_eq!(found, "scripts/probe.luau:2");
    }
}
