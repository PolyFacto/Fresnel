//! The type definitions of the scripts' API, for editors: what luau-lsp reads to check and complete scripts.

use std::fmt::Write as _;

use fresnel_ecs::World;

use crate::component::ComponentAccess;
use crate::event::EventType;
use crate::registry::{RegisteredLibrary, ScriptApi};
use crate::side::{Clock, Presentation, Side, Simulation};

/// The engine's own declarations, the same in every game.
const ENGINE: &str = r#"-- Fresnel's script API, for luau-lsp: written by the engine from what the game exposes. Do not edit.

-- An entity: a whole number, equal for the same entity, usable as a table key.
type Entity = number

declare world: {
    -- A new entity, with the components of the table, by name: `world.spawn({ Position = p })`.
    spawn: (components: { [string]: any }?) -> Entity,
    -- Despawns the entity, if it exists.
    despawn: (entity: Entity) -> (),
    exists: (entity: Entity) -> boolean,
    -- Every entity with all the components named, sorted.
    query: (...string) -> { Entity },
    -- Every entity whose `Tags` hold the tag, sorted.
    tagged: (tag: string) -> { Entity },
}

declare scene: {
    -- The entity numbered `number` in the scene file at `path`, once spawned.
    entity: (path: string, number: number) -> Entity?,
}

declare events: {
    -- Sends an event to the scripts, handled at their next run in `on_<name>`; the scripts of `target` handle it
    -- too.
    send: (name: string, fields: { [string]: any }?, target: Entity?) -> (),
}

declare input: {
    is_pressed: (action: string) -> boolean,
    just_pressed: (action: string) -> boolean,
    just_released: (action: string) -> boolean,
    -- The axis action's direction: x right, y up, z 0, of length 1 at most.
    axis: (action: string) -> vector,
}

declare script: {
    side: "simulation" | "presentation",
}
"#;

/// The type definitions of the scripts' API in `world`: the engine's globals, every component, event and library
/// the app's [`ScriptApi`] exposes, and both sides' clocks. A game writes them to a file (`fresnel.d.luau`) that
/// luau-lsp reads (its `definitionFiles` setting), so that editors check and complete its scripts.
#[must_use]
pub fn type_definitions(world: &World) -> String {
    let mut text = ENGINE.to_owned();
    write_clock(&mut text);
    if let Some(api) = world.resource::<ScriptApi>() {
        let api = api.contents();
        for component in &api.components {
            write_component(&mut text, component);
        }
        for event in &api.events {
            write_event(&mut text, event);
        }
        for library in &api.libraries {
            write_library(&mut text, library);
        }
    }
    text
}

/// `time`, with both sides' functions, each saying its side.
fn write_clock(text: &mut String) {
    let sides: [(&str, &[Clock]); 2] = [
        (Simulation::NAME, Simulation::clock()),
        (Presentation::NAME, Presentation::clock()),
    ];
    text.push_str("\ndeclare time: {\n");
    for (side, clock) in sides {
        for (name, description, _) in clock {
            // Writing to a `String` cannot fail.
            writeln!(
                text,
                "    -- {description} ({side} only)\n    {name}: () -> number,"
            )
            .ok();
        }
    }
    text.push_str("}\n");
}

/// A component's global, and the class of its view if it has fields.
fn write_component(text: &mut String, component: &ComponentAccess) {
    let name = component.name;
    let item = match &component.value {
        Some(value) => value.luau_type.to_owned(),
        None => {
            writeln!(text, "\ndeclare class {name}View").ok();
            for field in &component.fields {
                let note = if field.set.is_none() {
                    " -- read only"
                } else {
                    ""
                };
                let optional = if field.is_optional { "?" } else { "" };
                writeln!(
                    text,
                    "    {}: {}{optional}{note}",
                    field.name, field.luau_type
                )
                .ok();
            }
            text.push_str("end\n");
            format!("{name}View")
        }
    };
    writeln!(text, "\ndeclare {name}: {{").ok();
    for method in &component.methods {
        writeln!(
            text,
            "    {}: (entity: Entity, argument: {}) -> (),",
            method.name, method.argument_type
        )
        .ok();
    }
    text.push_str("    get_many: (entities: { Entity }, field: string?) -> { any },\n");
    text.push_str("    set_many: (entities: { Entity }, values: { any }, field: string?) -> (),\n");
    writeln!(text, "    [Entity]: {item}?,\n}}").ok();
}

/// A library's global, after the types its functions name, saying its side.
fn write_library(text: &mut String, registered: &RegisteredLibrary) {
    let library = registered.library;
    writeln!(
        text,
        "\n-- {} ({} only)\n{}",
        library.description, registered.side, library.types
    )
    .ok();
    writeln!(text, "declare {}: {{", library.name).ok();
    for function in library.functions {
        writeln!(
            text,
            "    -- {}\n    {}: {},",
            function.description, function.name, function.signature
        )
        .ok();
    }
    text.push_str("}\n");
}

/// An event's type, `BallRestEvent` for `ball_rest`, for its handlers' second parameter.
fn write_event(text: &mut String, event: &EventType) {
    let type_name: String = event
        .name
        .split('_')
        .map(|word| {
            let mut characters = word.chars();
            characters
                .next()
                .map(|first| first.to_ascii_uppercase().to_string() + characters.as_str())
                .unwrap_or_default()
        })
        .collect();
    writeln!(
        text,
        "\n-- {} Handled in `on_{}`.",
        event.description, event.name
    )
    .ok();
    writeln!(
        text,
        "type {type_name}Event = {{\n    name: \"{}\",",
        event.name
    )
    .ok();
    if event.is_targeted {
        text.push_str("    target: Entity,\n");
    }
    for (field, luau_type) in event.fields {
        writeln!(text, "    {field}: {luau_type},").ok();
    }
    text.push_str("}\n");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::{register_component, register_events, register_library};
    use crate::tags::Tags;
    use crate::{EventType, Library, LibraryFunction, ScriptEvents, ScriptValue};

    const RESTED: EventType = EventType {
        name: "ball_rest",
        description: "A ball came to rest.",
        fields: &[("ball", "Entity")],
        is_targeted: true,
    };

    const BELLS: Library = Library {
        name: "bells",
        description: "Bells to ring.",
        types: "type Ring = { loud: boolean? }",
        functions: &[LibraryFunction {
            name: "ring",
            description: "Rings a bell.",
            signature: "(bell: string, ring: Ring?) -> ()",
            call: |_, _| Ok(ScriptValue::Nil),
        }],
    };

    #[test]
    fn definitions_declare_libraries_with_their_side() {
        let mut world = World::new();
        register_library::<Presentation>(&mut world, &BELLS);
        let text = type_definitions(&world);
        let expected = "-- Bells to ring. (presentation only)\ntype Ring = { loud: boolean? }\ndeclare bells: {\n    -- Rings a bell.\n    ring: (bell: string, ring: Ring?) -> (),\n}";
        assert!(text.contains(expected), "{expected}\nin:\n{text}");
    }

    #[test]
    fn definitions_declare_components_and_events() {
        let mut world = World::new();
        register_component::<fresnel_app::Position>(&mut world);
        register_component::<Tags>(&mut world);
        register_events(
            &mut world,
            |_: &World, _: &mut ScriptEvents<Simulation>| {},
            &[RESTED],
        );
        let text = type_definitions(&world);
        for expected in [
            "declare Position: {",
            "    teleport: (entity: Entity, argument: vector) -> (),",
            "    [Entity]: vector?,",
            "    [Entity]: {string}?,",
            "type BallRestEvent = {\n    name: \"ball_rest\",\n    target: Entity,\n    ball: Entity,\n}",
            "    tick: () -> number,",
            "    frame_secs: () -> number,",
        ] {
            assert!(text.contains(expected), "{expected}\nin:\n{text}");
        }
    }
}
