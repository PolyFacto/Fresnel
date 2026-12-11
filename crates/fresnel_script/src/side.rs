//! The two sides scripts run on: the simulation (the game's rules, authoritative) and the presentation (what the
//! player sees and hears).

use fresnel_app::{ActionSnapshot, App, FrameTime, InputCommands, RngStreamName, SimulationTime};
use fresnel_assets::{
    SaveProblem, SceneComponent, SceneLoadContext, SceneSaveContext, VirtualPath,
};
use fresnel_ecs::{Component, Schedule, World};

use crate::component::{ComponentDescription, ScriptComponent};
use crate::event::{EventSource, ScriptEvent, ScriptEvents};

/// A side scripts run on, each in a virtual machine of its own ([ADR 0012], ADR 0060): [`Simulation`] or
/// [`Presentation`].
///
/// The two never share a value: a cosmetic script cannot change the game's state, nor draw from its random
/// numbers. A dedicated server runs the simulation's scripts only.
///
/// [ADR 0012]: https://github.com/PolyFacto/Fresnel/blob/main/docs/decisions/0012-multiplayer-ready-architecture.md
pub trait Side: sealed::Sealed + Send + Sync + Sized + 'static {
    /// The side's name, as scripts read it in `script.side`.
    const NAME: &'static str;
    /// The name of the stage running the side's scripts, and of its system.
    const STAGE: &'static str;
    /// The component attaching a script of this side to an entity.
    type Attached: ScriptComponent + AttachedScript;
    /// The random stream `math.random` starts from.
    type Random: RngStreamName;

    /// The schedule the side's scripts run in, and the world.
    fn schedule(app: &mut App) -> (&mut Schedule, &mut World);

    /// The player's actions as the side's scripts see them: the running tick's command, or the frame's.
    fn actions(world: &World) -> Option<&ActionSnapshot>;

    /// The side's clock, as `time.<name>()` gives it to scripts: each name, its Luau description, and its value.
    fn clock() -> &'static [Clock];

    /// Has the engine's `sources` report the tick's events to the side's `events`, before its scripts run: the
    /// simulation's only, which the presentation's receive from.
    #[doc(hidden)]
    fn report(world: &World, sources: &[EventSource], events: &mut ScriptEvents<Self>);

    /// Passes the events `delivered` to the side's scripts on to the other side's, if they receive them: from the
    /// simulation to the presentation.
    #[doc(hidden)]
    fn forward(world: &mut World, delivered: &[ScriptEvent]);
}

/// A function of the `time` table: its name, what it gives, and how it reads the world.
pub type Clock = (&'static str, &'static str, fn(&World) -> Option<f64>);

/// The simulation: scripts of the game's rules, run at each tick, deterministic (the same seed and commands
/// give the same game).
#[derive(Debug)]
pub struct Simulation;

/// The presentation: cosmetic scripts (effects, what the player sees), run once per frame after its ticks. They
/// read anything, and receive the events the simulation's scripts were delivered during the frame.
#[derive(Debug)]
pub struct Presentation;

/// The random stream of the simulation's scripts' `math.random`: `script.random`.
#[derive(Debug)]
pub struct SimulationRandom;

impl RngStreamName for SimulationRandom {
    const NAME: &'static str = "script.random";
}

/// The random stream of the presentation's scripts' `math.random`: `script.presentation_random`.
#[derive(Debug)]
pub struct PresentationRandom;

impl RngStreamName for PresentationRandom {
    const NAME: &'static str = "script.presentation_random";
}

impl Side for Simulation {
    const NAME: &'static str = "simulation";
    const STAGE: &'static str = "script.run";
    type Attached = Script;
    type Random = SimulationRandom;

    fn schedule(app: &mut App) -> (&mut Schedule, &mut World) {
        app.simulation_mut()
    }

    fn actions(world: &World) -> Option<&ActionSnapshot> {
        world
            .resource::<InputCommands<ActionSnapshot>>()
            .and_then(|commands| commands.current().last())
    }

    fn clock() -> &'static [Clock] {
        &[
            ("tick", "The running tick, counted from 0.", |world| {
                // Exact below 2⁵³ ticks: 4.7 million years at 60 Hz.
                world
                    .resource::<SimulationTime>()
                    .map(|time| time.tick() as f64)
            }),
            (
                "step_secs",
                "The duration of a tick, in seconds.",
                |world| {
                    world
                        .resource::<SimulationTime>()
                        .map(|time| f64::from(time.step_secs()))
                },
            ),
        ]
    }

    fn report(world: &World, sources: &[EventSource], events: &mut ScriptEvents<Self>) {
        for source in sources {
            source(world, events);
        }
    }

    fn forward(world: &mut World, delivered: &[ScriptEvent]) {
        if let Some(presentation) = world.resource_mut::<ScriptEvents<Presentation>>() {
            for event in delivered {
                presentation.send(event.clone());
            }
        }
    }
}

impl Side for Presentation {
    const NAME: &'static str = "presentation";
    const STAGE: &'static str = "script.presentation";
    type Attached = PresentationScript;
    type Random = PresentationRandom;

    fn schedule(app: &mut App) -> (&mut Schedule, &mut World) {
        app.presentation_mut()
    }

    fn actions(world: &World) -> Option<&ActionSnapshot> {
        world.resource::<ActionSnapshot>()
    }

    fn clock() -> &'static [Clock] {
        &[
            (
                "frame_secs",
                "The duration of the frame, in seconds: for cosmetic effects only.",
                |world| {
                    world
                        .resource::<FrameTime>()
                        .map(|time| f64::from(time.frame_secs()))
                },
            ),
            (
                "interpolation",
                "Where the frame stands between the last two ticks, in [0, 1).",
                |world| {
                    world
                        .resource::<FrameTime>()
                        .map(|time| f64::from(time.interpolation()))
                },
            ),
        ]
    }

    fn report(_: &World, _: &[EventSource], _: &mut ScriptEvents<Self>) {}

    fn forward(_: &mut World, _: &[ScriptEvent]) {}
}

/// A component attaching a script to its entity.
pub trait AttachedScript {
    /// The script's file.
    fn path(&self) -> &VirtualPath;
}

/// Attaches a simulation script to its entity, a component: `Script: "scripts/torch.luau"` in scene files.
///
/// Each entity runs its own instance of the script, with a `state` of its own whose `entity` is the entity; the
/// instance handles the events targeting the entity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Script(pub VirtualPath);

/// Attaches a presentation script to its entity, a component: `PresentationScript: "scripts/flicker.luau"`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresentationScript(pub VirtualPath);

/// Implements the traits of a component attaching a script.
macro_rules! attached_script {
    ($component:ident) => {
        impl Component for $component {}

        impl AttachedScript for $component {
            fn path(&self) -> &VirtualPath {
                &self.0
            }
        }

        impl ScriptComponent for $component {
            const NAME: &'static str = stringify!($component);

            fn describe(description: &mut ComponentDescription<Self>) {
                description.value(
                    |script| script.0.clone(),
                    |script, path| script.0 = path,
                    $component,
                );
            }
        }

        /// Written in scene files as the path of the script's file.
        impl SceneComponent for $component {
            const NAME: &'static str = stringify!($component);
            type Saved = VirtualPath;

            fn from_saved(saved: VirtualPath, _: &mut SceneLoadContext<'_>) -> Self {
                Self(saved)
            }

            fn to_saved(&self, _: &SceneSaveContext<'_>) -> Result<VirtualPath, SaveProblem> {
                Ok(self.0.clone())
            }
        }
    };
}

attached_script!(Script);
attached_script!(PresentationScript);

mod sealed {
    /// Only the engine's two sides exist.
    pub trait Sealed {}
    impl Sealed for super::Simulation {}
    impl Sealed for super::Presentation {}
}
