//! Libraries: global tables of functions an engine crate or a game gives the scripts of one side, such as the
//! presentation's `audio.play(path, { volume = 0.5 })`.

use fresnel_ecs::World;

use crate::value::{ScriptType, ScriptValue};

/// A global table of functions scripts call, `audio`, registered for one side by
/// [`register_library`](crate::register_library).
///
/// Its functions take plain values ([`ScriptValue`]); a table of fields given last is their options, by name:
/// `audio.play("sounds/hit.wav", { volume = 0.5, at = ball })`.
#[derive(Debug)]
pub struct Library {
    /// The global's name: `audio`.
    pub name: &'static str,
    /// What it is for, written above it in the type definitions.
    pub description: &'static str,
    /// The types its functions' signatures name, declared before it in the type definitions:
    /// `type PlayOptions = { volume: number?, ... }`. Empty if it names none.
    pub types: &'static str,
    /// Its functions.
    pub functions: &'static [LibraryFunction],
}

/// A function of a [`Library`].
#[derive(Debug)]
pub struct LibraryFunction {
    /// Its name in the library: `play`.
    pub name: &'static str,
    /// What it does, written above it in the type definitions.
    pub description: &'static str,
    /// Its parameters and results, as Luau writes a function's type: `(path: string, options: PlayOptions?) ->
    /// number?`.
    pub signature: &'static str,
    /// Runs it, with the world lent to the scripts: what it returns, or the error the script gets, at its line.
    pub call: fn(&mut World, &Arguments) -> Result<ScriptValue, String>,
}

/// The arguments a script gave a library's function: plain values, in order, and its options, a table of fields
/// given last.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Arguments {
    values: Vec<ScriptValue>,
    /// Sorted by name.
    options: Vec<(String, ScriptValue)>,
}

impl Arguments {
    /// The arguments `values`, in order, and the options `options`, by name.
    #[must_use]
    pub fn new(values: Vec<ScriptValue>, mut options: Vec<(String, ScriptValue)>) -> Self {
        options.sort_unstable_by(|(a, _), (b, _)| a.cmp(b));
        Self { values, options }
    }

    /// The argument at `index`, from 0: `nil` past the last.
    #[must_use]
    pub fn value(&self, index: usize) -> &ScriptValue {
        self.values.get(index).unwrap_or(&ScriptValue::Nil)
    }

    /// The argument at `index`, a `T`.
    ///
    /// # Errors
    ///
    /// What the script gets if it is missing or of another type.
    pub fn get<T: ScriptType>(&self, index: usize, world: &World) -> Result<T, String> {
        self.optional(index, world)?
            .ok_or_else(|| format!("argument {} expects a {}", index + 1, T::LUAU_TYPE))
    }

    /// The argument at `index`, a `T`, or `None` if it is missing or `nil`.
    ///
    /// # Errors
    ///
    /// What the script gets if it is of another type.
    pub fn optional<T: ScriptType>(
        &self,
        index: usize,
        world: &World,
    ) -> Result<Option<T>, String> {
        convert(self.value(index), world).map_err(|kind| {
            format!(
                "argument {} expects a {}, not a {kind}",
                index + 1,
                T::LUAU_TYPE
            )
        })
    }

    /// The option `name`: `nil` if not given.
    #[must_use]
    pub fn option_value(&self, name: &str) -> &ScriptValue {
        self.options
            .binary_search_by(|(option, _)| option.as_str().cmp(name))
            .map_or(&ScriptValue::Nil, |index| &self.options[index].1)
    }

    /// The option `name`, a `T`, or `None` if not given.
    ///
    /// # Errors
    ///
    /// What the script gets if it is of another type.
    pub fn option<T: ScriptType>(&self, name: &str, world: &World) -> Result<Option<T>, String> {
        convert(self.option_value(name), world)
            .map_err(|kind| format!("option `{name}` expects a {}, not a {kind}", T::LUAU_TYPE))
    }

    /// Checks that every option given is one of `known`, so that a misspelt option is an error rather than
    /// ignored.
    ///
    /// # Errors
    ///
    /// What the script gets for the first unknown option.
    pub fn check_options(&self, known: &[&str]) -> Result<(), String> {
        match self
            .options
            .iter()
            .find(|(name, _)| !known.contains(&name.as_str()))
        {
            Some((name, _)) => Err(format!(
                "no option is named `{name}` (the options: {})",
                known.join(", ")
            )),
            None => Ok(()),
        }
    }
}

/// `value` as a `T`, `None` if it is `nil`; the kind of what it is if it is not a `T`.
fn convert<T: ScriptType>(value: &ScriptValue, world: &World) -> Result<Option<T>, &'static str> {
    match value {
        ScriptValue::Nil => Ok(None),
        value => T::from_script(value, world).map(Some).ok_or(value.kind()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arguments() -> Arguments {
        Arguments::new(
            vec![ScriptValue::String("sounds/hit.wav".to_owned())],
            vec![
                ("volume".to_owned(), ScriptValue::Number(0.5)),
                ("looping".to_owned(), ScriptValue::Boolean(true)),
            ],
        )
    }

    #[test]
    fn arguments_are_read_by_index_and_options_by_name() {
        let world = World::new();
        let arguments = arguments();
        assert_eq!(
            arguments.get::<String>(0, &world),
            Ok("sounds/hit.wav".to_owned())
        );
        assert_eq!(arguments.optional::<f32>(1, &world), Ok(None));
        assert_eq!(arguments.option::<f32>("volume", &world), Ok(Some(0.5)));
        assert_eq!(arguments.option::<bool>("looping", &world), Ok(Some(true)));
        assert_eq!(arguments.option::<f32>("pitch", &world), Ok(None));
    }

    #[test]
    fn wrong_types_and_unknown_options_are_named() {
        let world = World::new();
        let arguments = arguments();
        assert_eq!(
            arguments.get::<f32>(0, &world),
            Err("argument 1 expects a number, not a string".to_owned())
        );
        assert_eq!(
            arguments.get::<f32>(1, &world),
            Err("argument 2 expects a number".to_owned())
        );
        assert_eq!(
            arguments.option::<String>("volume", &world),
            Err("option `volume` expects a string, not a number".to_owned())
        );
        assert_eq!(
            arguments.check_options(&["volume"]),
            Err("no option is named `looping` (the options: volume)".to_owned())
        );
        assert_eq!(arguments.check_options(&["looping", "volume"]), Ok(()));
    }
}
