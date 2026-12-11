//! The scripts of one side of a game, a resource: one virtual machine, the script files, the code of each, and
//! the instances running it, the game's and the entities'.

use std::collections::BTreeMap;
use std::marker::PhantomData;
use std::sync::Arc;

use fresnel_assets::{Assets, VirtualFileSystem, VirtualPath};
use fresnel_core::profile_set;
use fresnel_ecs::{Entity, QueryState, Resource, World};
use mlua::{Lua, Table};

use crate::api::{LentWorld, is_alive, to_lua};
use crate::code::{Loader, ScriptCode};
use crate::event::{ScriptEvent, ScriptEvents};
use crate::failure::describe;
use crate::files::ScriptFiles;
use crate::registry::{ApiContents, ScriptApi};
use crate::side::{AttachedScript, Side, Simulation};
use crate::value::entity_number;
use crate::vm::ScriptVm;
use crate::{Error, ScriptFile};

/// The field of an entity script's `state` holding its entity.
const ENTITY_FIELD: &str = "entity";
/// Fields of an event's table, besides its own: its name, and the entity it targets.
const EVENT_NAME_FIELD: &str = "name";
const EVENT_TARGET_FIELD: &str = "target";

/// Where a script the game runs stands ([`Scripts::status`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptStatus {
    /// Its file, or a module it requires, is not loaded yet; or its file failed to load and waits for a fix.
    Loading,
    /// Its functions are called.
    Running,
    /// An error stopped it; it runs again once its file, or a module it requires, changes.
    Stopped,
}

/// The scripts of side `S` of a game, a resource: the game's scripts ([`add_script`](crate::add_script)), run in
/// the order they were added, then the entities' ([`Script`](crate::Script) components), in the order of their
/// entities.
///
/// One sandboxed virtual machine runs them all, each file with globals of its own.
pub struct Scripts<S: Side> {
    vm: ScriptVm,
    files: ScriptFiles,
    /// The code of every file run, each once: instances name theirs by its place here, found without comparing
    /// paths at each call.
    code: Vec<ScriptCode>,
    /// The game's scripts, in the order added.
    game: Vec<Instance>,
    /// The entities' scripts.
    entities: BTreeMap<Entity, Instance>,
    /// The entities attaching a script, once the scripts ran.
    attached: Option<QueryState<(Entity, &'static S::Attached)>>,
    /// The entities found attached at the last run, kept to reuse its memory.
    seen: Vec<Entity>,
    side: PhantomData<fn() -> S>,
}

impl<S: Side> Resource for Scripts<S> {}

/// One instance of a script: the game's, or an entity's.
struct Instance {
    /// The place of its script's code in [`Scripts::code`].
    code: usize,
    /// The table passed to its functions: what it keeps from one call to the next, kept when its file reloads.
    state: Table,
    /// Whether `start` ran without error for its current state.
    has_started: bool,
    /// The entity it is attached to, for an entity's script.
    entity: Option<Entity>,
}

impl Instance {
    /// An instance of the script whose code is at `code`, attached to `entity` if any, with a new state.
    fn new(lua: &Lua, code: usize, entity: Option<Entity>) -> mlua::Result<Self> {
        Ok(Self {
            state: new_state(lua, entity)?,
            code,
            has_started: false,
            entity,
        })
    }
}

/// What a run calls on an instance.
#[derive(Clone, Copy)]
enum Step<'a> {
    /// `start`, if it has not run yet.
    Start,
    /// The handler of an event, with the event's table.
    Event(&'a ScriptEvent, &'a Table),
    /// `tick`.
    Tick,
}

impl Step<'_> {
    /// Whether the step is due for `instance`: `start` until it ran, the rest after.
    fn concerns(self, instance: &Instance) -> bool {
        matches!(self, Step::Start) != instance.has_started
    }
}

impl<S: Side> Scripts<S> {
    /// No script, in a virtual machine whose `math.random` starts from `seed`.
    pub(crate) fn new(seed: u64) -> Result<Self, Error> {
        Ok(Self {
            vm: ScriptVm::new::<S>(seed)?,
            files: ScriptFiles::default(),
            code: Vec::new(),
            game: Vec::new(),
            entities: BTreeMap::new(),
            attached: None,
            seen: Vec::new(),
            side: PhantomData,
        })
    }

    /// Runs the script at `path` as a game script from the next run on. A path added again changes nothing.
    pub(crate) fn add(&mut self, path: &VirtualPath) -> Result<(), Error> {
        let code = self.code_of(path);
        if !self.game.iter().any(|instance| instance.code == code) {
            let instance = Instance::new(self.vm.lua(), code, None).map_err(Error::Vm)?;
            self.game.push(instance);
        }
        Ok(())
    }

    /// The place of the code of the script at `path`, added if no instance ran it yet.
    fn code_of(&mut self, path: &VirtualPath) -> usize {
        self.code
            .iter()
            .position(|code| code.path() == path)
            .unwrap_or_else(|| {
                self.code.push(ScriptCode::new(path.clone()));
                self.code.len() - 1
            })
    }

    /// Where the script at `path` stands, or `None` if no game script nor entity runs it.
    #[must_use]
    pub fn status(&self, path: &VirtualPath) -> Option<ScriptStatus> {
        self.code
            .iter()
            .find(|code| code.path() == path)
            .map(ScriptCode::status)
    }

    /// The table the game script at `path` keeps its state in.
    #[cfg(test)]
    pub(crate) fn state(&self, path: &VirtualPath) -> Option<&Table> {
        self.game
            .iter()
            .find(|instance| self.code[instance.code].path() == path)
            .map(|instance| &instance.state)
    }

    /// Runs the scripts once, on `world`: takes in the script files loaded or reloaded since the previous run,
    /// the entities attaching scripts, and the events; then runs the files that must, `start` where it has not
    /// run, the handlers of the events, and `tick`.
    pub(crate) fn run(&mut self, world: &mut World) {
        let Some(mut assets) = world.remove_resource::<Assets<ScriptFile>>() else {
            return;
        };
        let Some(files) = world.remove_resource::<VirtualFileSystem>() else {
            world.insert_resource(assets);
            return;
        };
        let api = world
            .resource::<ScriptApi>()
            .map(ScriptApi::contents)
            .unwrap_or_default();
        let events = deliver_events::<S>(world, &api);
        self.take_changed_files(&assets);
        if let Err(error) = self.attach(world) {
            fresnel_core::error!("cannot attach scripts to entities: {}", describe(&error));
        }
        if let Err(error) = self.vm.install(&api, S::NAME) {
            fresnel_core::error!(
                "cannot expose components and libraries to scripts: {}",
                describe(&error)
            );
        }
        let lua = self.vm.lua().clone();
        let lent = LentWorld::new(&lua, world, Arc::clone(&api));
        self.update_code(&files, &mut assets);
        drop(lent);
        // Back in the world for the scripts' calls, which may load content: `audio.play` loads its sound.
        world.insert_resource(files);
        let lent = LentWorld::new(&lua, world, api);
        let result = self.call_all(&lua, &events);
        drop(lent);
        if let Err(error) = result {
            fresnel_core::error!("the {} scripts cannot run: {}", S::NAME, describe(&error));
        }
        world.insert_resource(assets);
        record_counters::<S>(self.game.len() + self.entities.len(), self.vm.used_memory());
    }

    /// Marks for running again the files whose code changed in `assets` since the previous run.
    fn take_changed_files(&mut self, assets: &Assets<ScriptFile>) {
        let changed = self.files.update(assets, &mut self.vm.code());
        if changed.has_module {
            self.vm.code().forget_loaded_modules();
        }
        for code in &mut self.code {
            if changed.has_module || changed.paths.contains(code.path()) {
                code.run_file_again();
            }
        }
    }

    /// Keeps an instance for each entity attaching a script: new ones for entities that gained the component or
    /// changed its path, none for those that lost it or were despawned.
    fn attach(&mut self, world: &mut World) -> mlua::Result<()> {
        let query = self.attached.get_or_insert_with(|| QueryState::new(world));
        self.seen.clear();
        let mut added = Vec::new();
        for (entity, attached) in query.iter(world) {
            match self.entities.get(&entity) {
                Some(instance) if self.code[instance.code].path() == attached.path() => {
                    self.seen.push(entity)
                }
                _ => added.push((entity, attached.path().clone())),
            }
        }
        self.seen.sort_unstable();
        let seen = &self.seen;
        self.entities
            .retain(|entity, _| seen.binary_search(entity).is_ok());
        for (entity, path) in added {
            let code = self.code_of(&path);
            let instance = Instance::new(self.vm.lua(), code, Some(entity))?;
            self.entities.insert(entity, instance);
        }
        Ok(())
    }

    /// Runs the files of the scripts that must, loading them from `files` into `assets`.
    fn update_code(&mut self, files: &VirtualFileSystem, assets: &mut Assets<ScriptFile>) {
        for code in &mut self.code {
            code.update(Loader {
                vm: &self.vm,
                script_files: &mut self.files,
                files,
                assets,
            });
        }
    }

    /// Calls `start` where it has not run, then the handlers of `events`, then `tick`, on every instance whose
    /// entity, if any, is alive in `world`.
    fn call_all(&mut self, lua: &Lua, events: &[ScriptEvent]) -> mlua::Result<()> {
        let lives = |entity: Option<Entity>| entity.is_none_or(|entity| is_alive(lua, entity));
        self.for_each_instance(&lives, |_| true, Step::Start)?;
        for event in events {
            let table = event_table(lua, event)?;
            let targets = |instance: &Instance| {
                instance.entity.is_none() || instance.entity == event.targeted()
            };
            self.for_each_instance(&lives, targets, Step::Event(event, &table))?;
        }
        self.for_each_instance(&lives, |_| true, Step::Tick)
    }

    /// Calls `step` on each instance `concerned` selects whose entity `lives`: the game's, then the entities'.
    fn for_each_instance(
        &mut self,
        lives: &impl Fn(Option<Entity>) -> bool,
        concerned: impl Fn(&Instance) -> bool,
        step: Step<'_>,
    ) -> mlua::Result<()> {
        let Self {
            vm,
            code,
            game,
            entities,
            ..
        } = self;
        for instance in game.iter_mut().chain(entities.values_mut()) {
            if step.concerns(instance) && concerned(instance) && lives(instance.entity) {
                call(vm, &mut code[instance.code], instance, step)?;
            }
        }
        Ok(())
    }
}

/// Calls `step` on `instance`, running `code`; an error raised by the script stops `code`.
///
/// # Errors
///
/// An error of the virtual machine if it lacks memory.
fn call(
    vm: &ScriptVm,
    code: &mut ScriptCode,
    instance: &mut Instance,
    step: Step<'_>,
) -> mlua::Result<()> {
    let Some(functions) = code.functions() else {
        return Ok(());
    };
    let result = match step {
        Step::Start => {
            let result = functions
                .start
                .as_ref()
                .map_or(Ok(()), |start| vm.call(start, &instance.state));
            if result.is_ok() {
                instance.has_started = true;
            } else {
                // What `start` set before failing is not kept: it runs again, from scratch, once fixed.
                instance.state = new_state(vm.lua(), instance.entity)?;
            }
            result
        }
        Step::Event(event, table) => match functions.handler(event.name()) {
            Some(handler) => vm.call(handler, (&instance.state, table)),
            None => return Ok(()),
        },
        Step::Tick => match &functions.tick {
            Some(tick) => vm.call(tick, &instance.state),
            None => return Ok(()),
        },
    };
    if let Err(error) = result {
        code.stop(&describe(&error));
    }
    Ok(())
}

/// A new state, holding `entity` for an entity's script.
fn new_state(lua: &Lua, entity: Option<Entity>) -> mlua::Result<Table> {
    let state = lua.create_table()?;
    if let Some(entity) = entity {
        state.raw_set(ENTITY_FIELD, entity_number(entity))?;
    }
    Ok(state)
}

/// The table a handler receives for `event`: its fields, its name, and its target if any.
fn event_table(lua: &Lua, event: &ScriptEvent) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    for (name, value) in event.fields() {
        table.raw_set(name, to_lua(lua, value)?)?;
    }
    table.raw_set(EVENT_NAME_FIELD, event.name())?;
    if let Some(target) = event.targeted() {
        table.raw_set(EVENT_TARGET_FIELD, entity_number(target))?;
    }
    table.set_readonly(true);
    Ok(table)
}

/// The events side `S`'s scripts handle in this run: those waiting, after the engine's sources reported the
/// tick's, which the simulation's then forwards to the presentation's.
fn deliver_events<S: Side>(world: &mut World, api: &ApiContents) -> Vec<ScriptEvent> {
    let mut events = world
        .remove_resource::<ScriptEvents<S>>()
        .unwrap_or_default();
    S::report(world, &api.sources, &mut events);
    let delivered = events.deliver().to_vec();
    world.insert_resource(events);
    S::forward(world, &delivered);
    delivered
}

/// Records the profiling counters of side `S`: its instances and their memory.
fn record_counters<S: Side>(instances: usize, memory_bytes: usize) {
    if S::NAME == Simulation::NAME {
        profile_set!("script.scripts", instances as u64);
        profile_set!("script.memory_bytes", memory_bytes as u64);
    } else {
        profile_set!("script.presentation_scripts", instances as u64);
        profile_set!("script.presentation_memory_bytes", memory_bytes as u64);
    }
}
