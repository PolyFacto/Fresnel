//! The scripts' API through headless games (ADR 0060): components read and written, entities spawned, found and
//! despawned, scripts attached to entities, events, input, deterministic math, and the presentation's scripts.

mod game;

use std::time::Instant;

use fresnel_app::{ActionSnapshot, ButtonSnapshot, Position};
use fresnel_assets::{Assets, Scene, SceneSpawner, VirtualFileSystem, spawn_scenes, update_assets};
use fresnel_core::math::Vec3;
use fresnel_core::math::deterministic;
use fresnel_ecs::{Entity, World};
use fresnel_script::{
    EventType, Library, LibraryFunction, Presentation, Script, ScriptEvent, ScriptEvents,
    ScriptFile, ScriptStatus, ScriptValue, Simulation, Tags, register_events, register_library,
};
use game::{Badge, Counter, Game, LOAD_TIMEOUT, Layer, Mark, Probe, path};

/// The game script of most tests.
const RULES: &str = "scripts/rules.luau";

#[test]
fn scripts_read_and_write_components() {
    let mut game = Game::new(
        "components",
        &[(
            RULES,
            r#"
local rules = {}
function rules.start(state)
    state.mover = world.spawn({ Position = vector.create(1, 2, 3), Tags = { "mover" } })
    state.probe = world.spawn({ Probe = { value = 5, label = "probe" }, Tags = { "probe" } })
end
function rules.tick(state)
    Position[state.mover] += vector.create(1, 0, 0)
    Probe[state.probe].value += 1
    Probe.add(state.probe, 0.5)
end
return rules
"#,
        )],
    );
    game.add_script(RULES);
    game.tick_until(RULES, ScriptStatus::Running);
    let mover = game.tagged("mover")[0];
    let probe = game.tagged("probe")[0];
    let start = game
        .world()
        .get::<Position>(mover)
        .expect("a position")
        .current;
    let value = game.world().get::<Probe>(probe).expect("a probe").value;
    game.tick();
    game.tick();
    assert_eq!(
        game.world()
            .get::<Position>(mover)
            .expect("a position")
            .current,
        start + Vec3::new(2.0, 0.0, 0.0)
    );
    let probe = game.world().get::<Probe>(probe).expect("a probe").clone();
    assert_eq!(probe.value, value + 2.0);
    assert_eq!(probe.label, "probe");
    assert!(probe.total > 0.0);
}

#[test]
fn whole_components_are_set_and_removed() {
    let mut game = Game::new(
        "whole_components",
        &[(
            RULES,
            r#"
return {
    start = function(state)
        state.entity = world.spawn({ Tags = { "target" } })
        Probe[state.entity] = { label = "set" }
        Counter[state.entity] = 4
    end,
    tick = function(state)
        Counter[state.entity] = nil
        Tags[state.entity] = { "target", "done" }
    end,
}
"#,
        )],
    );
    game.add_script(RULES);
    game.tick_until(RULES, ScriptStatus::Running);
    let entity = game.tagged("done")[0];
    assert_eq!(
        game.world()
            .get::<Probe>(entity)
            .map(|probe| probe.label.as_str()),
        Some("set")
    );
    assert!(game.world().get::<Counter>(entity).is_none(), "removed");
}

#[test]
fn fields_are_set_in_the_order_the_component_describes_them() {
    let mut game = Game::new(
        "ordered_fields",
        &[(
            RULES,
            r#"
return {
    start = function(state)
        -- The radius comes before the shape in the table's order, yet the ring is made first.
        world.spawn({ Mark = { radius = 3, shape = "ring" }, Layer = -2, Tags = { "ring" } })
        state.dot = world.spawn({ Mark = {}, Tags = { "dot" } })
    end,
    tick = function(state)
        if Mark[state.dot].radius == nil then
            Tags[state.dot] = { "dot", "without radius" }
        end
    end,
}
"#,
        )],
    );
    game.add_script(RULES);
    game.tick_until(RULES, ScriptStatus::Running);
    game.tick();
    let ring = game.tagged("ring")[0];
    assert_eq!(
        game.world().get::<Mark>(ring),
        Some(&Mark::Ring { radius: 3.0 })
    );
    assert_eq!(game.world().get::<Layer>(ring), Some(&Layer(-2)));
    assert_eq!(game.tagged("without radius").len(), 1, "read as nil");
}

#[test]
fn fields_left_unset_read_nil_and_are_unset_by_nil() {
    let mut game = Game::new(
        "unset_fields",
        &[(
            RULES,
            r#"
return {
    start = function(state)
        state.limited = world.spawn({ Probe = { limit = 2 }, Tags = { "limited" } })
        state.free = world.spawn({ Probe = {}, Tags = { "free" } })
    end,
    tick = function(state)
        if Probe[state.free].limit == nil and Probe[state.limited].limit == 2 then
            Probe[state.limited].limit = nil
            Probe[state.free].limit = 5
        end
    end,
}
"#,
        )],
    );
    game.add_script(RULES);
    game.tick_until(RULES, ScriptStatus::Running);
    game.tick();
    let mut limit = |tag| {
        let probe = game.tagged(tag)[0];
        game.world().get::<Probe>(probe).expect("a probe").limit
    };
    assert_eq!(limit("limited"), None, "unset by nil");
    assert_eq!(limit("free"), Some(5.0));
}

#[test]
fn assets_are_named_by_their_path() {
    let mut game = Game::new(
        "asset_fields",
        &[(
            RULES,
            r#"
return {
    start = function(state)
        state.badge = world.spawn({ Badge = { script = "scripts/rules.luau" }, Tags = { "badge" } })
    end,
    tick = function(state)
        if Badge[state.badge].script == "scripts/rules.luau" then
            Counter[state.badge] = 1
        end
    end,
}
"#,
        )],
    );
    game.add_script(RULES);
    game.tick_until(RULES, ScriptStatus::Running);
    game.tick();
    let badge = game.tagged("badge")[0];
    let world = game.world();
    let script = world.get::<Badge>(badge).expect("a badge").0;
    let loaded = world
        .resource::<Assets<ScriptFile>>()
        .and_then(|scripts| scripts.find(&path(RULES)));
    assert_eq!(Some(script), loaded, "the script's own file, loaded once");
    assert_eq!(
        world.get::<Counter>(badge),
        Some(&Counter(1.0)),
        "read back"
    );
}

#[test]
fn mistakes_stop_the_script_at_their_line() {
    for (test, source) in [
        ("unknown_field", "Probe[state.probe].valeu = 1"),
        ("read_only_field", "Probe[state.probe].total = 1"),
        ("wrong_type", "Probe[state.probe].value = \"one\""),
        ("unknown_component", "world.spawn({ Sprit = 1 })"),
        (
            "missing_field",
            "Mark[world.spawn({ Mark = {} })].radius = 1",
        ),
        (
            "unknown_field_spawned",
            "world.spawn({ Mark = { radius = 1, shap = \"ring\" } })",
        ),
        ("fractional_integer", "Layer[state.probe] = 1.5"),
    ] {
        let source = format!(
            "return {{\n    start = function(state) state.probe = world.spawn({{ Probe = {{}} }}) end,\n    tick = function(state)\n        {source}\n    end,\n}}"
        );
        let mut game = Game::new(test, &[(RULES, &source)]);
        game.add_script(RULES);
        game.tick_until(RULES, ScriptStatus::Stopped);
    }
}

#[test]
fn queries_and_batches_find_and_change_many_entities() {
    let mut game = Game::new(
        "batches",
        &[(
            RULES,
            r#"
return {
    tick = function(state)
        local counted = world.query("Counter", "Tags")
        local values = Counter.get_many(counted)
        for index, value in values do
            values[index] = value * 2
        end
        Counter.set_many(counted, values)
        for _, entity in world.tagged("gone") do
            world.despawn(entity)
        end
    end,
}
"#,
        )],
    );
    let world = game.world();
    let counted: Vec<_> = (1..=3)
        .map(|value| world.spawn((Counter(value as f32), Tags(vec!["counted".to_owned()]))))
        .collect();
    let untagged = world.spawn((Counter(1.0),));
    let gone = world.spawn((Tags(vec!["gone".to_owned()]),));
    game.add_script(RULES);
    game.tick_until(RULES, ScriptStatus::Running);
    let before: Vec<f32> = counted.iter().map(|&entity| game.counter(entity)).collect();
    game.tick();
    for (&entity, before) in counted.iter().zip(before) {
        assert_eq!(game.counter(entity), before * 2.0);
    }
    assert_eq!(game.counter(untagged), 1.0, "without tags, not queried");
    assert!(!game.world().is_alive(gone));
}

#[test]
fn entity_scripts_run_per_entity_with_their_own_state() {
    let script = "scripts/spinner.luau";
    let mut game = Game::new(
        "entity_scripts",
        &[(
            script,
            r#"
return {
    start = function(state) state.step = Counter[state.entity] end,
    tick = function(state) Counter[state.entity] += state.step end,
}
"#,
        )],
    );
    // Scripting comes with the first script; an entity script alone needs it added.
    fresnel_script::add_scripting::<Simulation>(&mut game.app).expect("scripting can be set up");
    let world = game.world();
    let slow = world.spawn((Counter(1.0), Script(path(script))));
    let fast = world.spawn((Counter(10.0), Script(path(script))));
    game.tick_until(script, ScriptStatus::Running);
    let (slow_before, fast_before) = (game.counter(slow), game.counter(fast));
    game.tick();
    assert_eq!(game.counter(slow), slow_before + 1.0);
    assert_eq!(game.counter(fast), fast_before + 10.0);
    game.world().despawn(fast).expect("alive");
    game.tick();
    assert_eq!(game.counter(slow), slow_before + 2.0, "the others run on");
}

#[test]
fn events_reach_game_scripts_and_the_scripts_of_their_target() {
    let (rules, listener) = (RULES, "scripts/listener.luau");
    let mut game = Game::new(
        "events",
        &[
            (
                rules,
                r#"
return {
    start = function(state) state.counter = world.tagged("rules")[1] end,
    on_ping = function(state, event)
        Counter[state.counter] += event.amount
        events.send("pong", { tick = time.tick() })
    end,
    on_pong = function(state, event)
        Probe[state.counter] = { value = time.tick() - event.tick }
    end,
}
"#,
            ),
            (
                listener,
                "return { on_ping = function(state, event) Counter[state.entity] += event.amount end }",
            ),
        ],
    );
    let world = game.world();
    let counter = world.spawn((Counter(0.0), Tags(vec!["rules".to_owned()])));
    let target = world.spawn((Counter(0.0), Script(path(listener))));
    let bystander = world.spawn((Counter(0.0), Script(path(listener))));
    game.add_script(rules);
    game.tick_until(rules, ScriptStatus::Running);
    game.tick_until(listener, ScriptStatus::Running);
    game.world()
        .resource_mut::<ScriptEvents<Simulation>>()
        .expect("scripting adds its events")
        .send(
            ScriptEvent::new("ping")
                .target(target)
                .with("amount", ScriptValue::Number(2.0)),
        );
    game.tick();
    assert_eq!(
        game.counter(counter),
        2.0,
        "game scripts handle every event"
    );
    assert_eq!(game.counter(target), 2.0, "the target's scripts handle it");
    assert_eq!(game.counter(bystander), 0.0, "other entities' do not");
    game.tick();
    let delay = game
        .world()
        .get::<Probe>(counter)
        .expect("pong handled")
        .value;
    assert_eq!(
        delay, 1.0,
        "an event a script sends is handled at the next tick"
    );
}

#[test]
fn scripts_find_a_scene_s_entities_by_their_number() {
    let scene = "scenes/level.scene.ron";
    let mut game = Game::new(
        "scene_entities",
        &[
            (
                scene,
                r#"(entities: { 7: (Tags: ["door"]), 9: (Tags: ["key"]) })"#,
            ),
            (
                RULES,
                r#"
return {
    tick = function(state)
        local door = scene.entity("scenes/level.scene.ron", 7)
        if door and not scene.entity("scenes/level.scene.ron", 8) then
            Tags[door] = { "door", "found" }
        end
    end,
}
"#,
            ),
        ],
    );
    let world = game.world();
    let mut scenes = Assets::<Scene>::new();
    let mut spawner = SceneSpawner::new();
    let files = world
        .resource::<VirtualFileSystem>()
        .expect("the game has content");
    spawner.spawn(scenes.load(files, &path(scene)));
    world.insert_resource(scenes);
    world.insert_resource(spawner);
    // Scripting makes `Tags` known to scenes.
    game.add_script(RULES);
    let (schedule, world) = game.app.simulation_mut();
    let stage = schedule.add_stage("test.scenes");
    schedule.add_system(world, stage, "test.load_scenes", update_assets::<Scene>);
    schedule.add_system(world, stage, "test.spawn_scenes", spawn_scenes);
    let started = Instant::now();
    while game.tagged("found").is_empty() {
        assert!(
            started.elapsed() < LOAD_TIMEOUT,
            "the script finds the door"
        );
        game.tick();
    }
    assert_eq!(game.tagged("found"), game.tagged("door"));
}

/// Rung by the tests, reported to scripts by [`report_bell`].
struct Bell(bool);
impl fresnel_ecs::Resource for Bell {}

const RANG: EventType = EventType {
    name: "rang",
    description: "The bell rang.",
    fields: &[],
    is_targeted: false,
};

fn report_bell(world: &World, events: &mut ScriptEvents<Simulation>) {
    if world.resource::<Bell>().is_some_and(|bell| bell.0) {
        events.send(ScriptEvent::new("rang"));
    }
}

#[test]
fn engine_events_are_handled_in_the_tick_they_happen() {
    let mut game = Game::new(
        "engine_events",
        &[(
            RULES,
            r#"
return {
    on_rang = function(state) Counter[world.tagged("rules")[1]] = time.tick() end,
}
"#,
        )],
    );
    let counter = game
        .world()
        .spawn((Counter(-1.0), Tags(vec!["rules".to_owned()])));
    game.world().insert_resource(Bell(false));
    register_events(game.world(), report_bell, &[RANG]);
    game.add_script(RULES);
    game.tick_until(RULES, ScriptStatus::Running);
    game.world().insert_resource(Bell(true));
    let tick = game.app.next_tick();
    game.tick();
    assert_eq!(game.counter(counter), tick as f32);
}

#[test]
fn scripts_read_input_through_the_tick_s_commands() {
    let mut game = Game::new(
        "input",
        &[(
            RULES,
            r#"
return {
    tick = function(state)
        if input.just_pressed("hole.restart") then
            Counter[world.tagged("rules")[1]] += 1
        end
    end,
}
"#,
        )],
    );
    game.app.add_input_stream::<ActionSnapshot>();
    let counter = game
        .world()
        .spawn((Counter(0.0), Tags(vec!["rules".to_owned()])));
    game.add_script(RULES);
    game.tick_until(RULES, ScriptStatus::Running);
    let mut pressed = ActionSnapshot::default();
    pressed.push_button(ButtonSnapshot {
        name: "hole.restart",
        is_pressed: true,
        just_pressed: true,
        just_released: false,
    });
    game.app.send_input(pressed);
    game.tick();
    game.tick();
    assert_eq!(
        game.counter(counter),
        1.0,
        "seen by the tick it was sent to only"
    );
}

#[test]
fn math_gives_the_engine_s_deterministic_results() {
    let mut game = Game::new(
        "math",
        &[(
            RULES,
            r#"
return {
    start = function(state)
        local x = 1.2345
        local results = { math.sin(x), math.cos(x), math.exp(x), math.log(x), math.atan2(x, 2), math.pow(x, 3.3) }
        for index, result in results do
            world.spawn({ Counter = result, Tags = { "result" .. index } })
        end
    end,
}
"#,
        )],
    );
    game.add_script(RULES);
    game.tick_until(RULES, ScriptStatus::Running);
    let x = 1.2345;
    let expected = [
        deterministic::sin(x),
        deterministic::cos(x),
        deterministic::exp(x),
        deterministic::ln(x),
        deterministic::atan2(x, 2.0),
        deterministic::pow(x, 3.3),
    ];
    for (index, expected) in expected.into_iter().enumerate() {
        let entity = game.tagged(&format!("result{}", index + 1))[0];
        assert_eq!(
            game.counter(entity),
            expected as f32,
            "result {}",
            index + 1
        );
    }
}

#[test]
fn the_same_seed_plays_the_same_game() {
    let play = || {
        let mut game = Game::new(
            "same_seed",
            &[(
                RULES,
                r#"
return {
    start = function(state) state.mover = world.spawn({ Position = vector.zero, Tags = { "mover" } }) end,
    tick = function(state)
        local angle = math.random() * 2 * math.pi
        Position[state.mover] += vector.create(math.cos(angle), math.sin(angle), 0) * 0.1
    end,
}
"#,
            )],
        );
        game.add_script(RULES);
        game.tick_until(RULES, ScriptStatus::Running);
        for _ in 0..100 {
            game.tick();
        }
        let mover = game.tagged("mover")[0];
        let point = game
            .world()
            .get::<Position>(mover)
            .expect("a position")
            .current;
        point.to_array().map(f32::to_bits)
    };
    // Loads finish in the background, after more or fewer ticks: the scripts start then, and draw from then on,
    // so the game plays the same whenever they start.
    assert_eq!(play(), play());
}

#[test]
fn presentation_scripts_run_each_frame_and_hear_the_simulation() {
    let (rules, look) = (RULES, "scripts/look.luau");
    let mut game = Game::new(
        "presentation",
        &[
            (
                rules,
                r#"
return {
    tick = function(state) events.send("ticked", { side = script.side }) end,
}
"#,
            ),
            (
                look,
                r#"
return {
    on_ticked = function(state, event)
        local counter = world.tagged("look")[1]
        if event.side == "simulation" and script.side == "presentation" then
            Counter[counter] += 1
        end
    end,
}
"#,
            ),
        ],
    );
    let counter = game
        .world()
        .spawn((Counter(0.0), Tags(vec!["look".to_owned()])));
    game.add_script(rules);
    game.add_presentation_script(look);
    game.frame_until_running(look);
    game.run_until(Game::frame, |game| {
        game.status::<Simulation>(rules) == Some(ScriptStatus::Running)
    });
    let before = game.counter(counter);
    game.frame();
    game.frame();
    assert_eq!(
        game.counter(counter),
        before + 2.0,
        "one event per tick, one tick per frame"
    );
    assert!(
        game.app
            .world()
            .resource::<ScriptEvents<Presentation>>()
            .is_some(),
        "each side has its events"
    );
}

/// A library of the presentation: `counters.add(entity, amount, { twice = true })` adds to an entity's counter;
/// `counters.has_content()` tells whether the game's content is in reach, as libraries loading files need.
const COUNTERS: Library = Library {
    name: "counters",
    description: "Counters, for the tests.",
    types: "",
    functions: &[
        LibraryFunction {
            name: "add",
            description: "Adds `amount` to the entity's counter, twice if told so; returns the new value.",
            signature: "(entity: Entity, amount: number, options: { twice: boolean? }?) -> number",
            call: |world, arguments| {
                arguments.check_options(&["twice"])?;
                let entity = arguments.get::<Entity>(0, world)?;
                let amount = arguments.get::<f32>(1, world)?;
                let times = if arguments.option::<bool>("twice", world)? == Some(true) {
                    2.0
                } else {
                    1.0
                };
                let counter = world
                    .get_mut::<Counter>(entity)
                    .ok_or("the entity has no counter")?;
                counter.0 += amount * times;
                Ok(ScriptValue::Number(f64::from(counter.0)))
            },
        },
        LibraryFunction {
            name: "has_content",
            description: "Whether the game's content is in reach.",
            signature: "() -> boolean",
            call: |world, _| {
                Ok(ScriptValue::Boolean(
                    world.resource::<VirtualFileSystem>().is_some(),
                ))
            },
        },
    ],
};

#[test]
fn libraries_are_called_by_the_scripts_of_their_side_only() {
    let (rules, look) = (RULES, "scripts/look.luau");
    let calls = r#"
return {
    tick = function(state)
        local counter = world.tagged("counted")[1]
        assert(counters.has_content())
        assert(counters.add(counter, 1) == Counter[counter])
        counters.add(counter, 10, { twice = true })
    end,
}
"#;
    let mut game = Game::new("libraries", &[(rules, calls), (look, calls)]);
    let counter = game
        .world()
        .spawn((Counter(0.0), Tags(vec!["counted".to_owned()])));
    register_library::<Presentation>(game.world(), &COUNTERS);
    game.add_script(rules);
    game.add_presentation_script(look);
    game.frame_until_running(look);
    let before = game.counter(counter);
    game.frame();
    assert_eq!(game.counter(counter), before + 21.0);
    game.tick_until(rules, ScriptStatus::Stopped);

    let misspelt = r#"
return {
    tick = function(state) counters.add(world.tagged("counted")[1], 1, { twise = true }) end,
}
"#;
    let mut game = Game::new("library_mistakes", &[(look, misspelt)]);
    game.world()
        .spawn((Counter(0.0), Tags(vec!["counted".to_owned()])));
    register_library::<Presentation>(game.world(), &COUNTERS);
    game.add_presentation_script(look);
    game.run_until(Game::frame, |game| {
        game.status::<Presentation>(look) == Some(ScriptStatus::Stopped)
    });
}

#[cfg(feature = "dev")]
mod hot_reload {
    use super::*;

    #[test]
    fn a_reloaded_entity_script_keeps_its_state_and_its_entities() {
        let script = "scripts/spinner.luau";
        let counting = |step: u32| {
            format!(
                "return {{\n    start = function(state) state.ticks = 0 end,\n    tick = function(state)\n        state.ticks += 1\n        Counter[state.entity] = state.ticks * {step}\n    end,\n}}"
            )
        };
        let mut game = Game::new("reload_entity", &[(script, &counting(1))]);
        fresnel_script::add_scripting::<Simulation>(&mut game.app)
            .expect("scripting can be set up");
        let entity = game.world().spawn((Counter(0.0), Script(path(script))));
        game.tick_until(script, ScriptStatus::Running);
        game.tick();
        let ticks = game.counter(entity);
        let physical = game.write(script, &counting(1000));
        game.world()
            .resource_mut::<fresnel_assets::VirtualFileSystem>()
            .expect("the game has content")
            .refresh(&[physical])
            .expect("test content can be scanned again");
        game.run_until(Game::tick, |game| game.counter(entity) >= 1000.0);
        let reloaded_ticks = game.counter(entity) / 1000.0;
        assert!(
            reloaded_ticks > ticks,
            "its state counted on: {reloaded_ticks} after {ticks}"
        );
        assert!(game.world().is_alive(entity));
    }
}
