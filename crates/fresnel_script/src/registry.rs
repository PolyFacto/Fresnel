//! What the engine and the game expose to scripts: their components, their events and their libraries.

use std::sync::Arc;

use fresnel_ecs::{Resource, World};

use crate::component::{ComponentAccess, ScriptComponent};
use crate::event::{EventSource, EventType};
use crate::library::Library;
use crate::side::Side;

/// The components, events and libraries scripts see, a resource: filled when the app is set up, by
/// [`register_component`], [`register_events`] and [`register_library`], before the scripts first run.
#[derive(Default)]
pub struct ScriptApi {
    /// Shared with the scripts' virtual machines while they run; only changed between their runs.
    contents: Arc<ApiContents>,
}

impl Resource for ScriptApi {}

/// The contents of the [`ScriptApi`].
#[derive(Default)]
pub(crate) struct ApiContents {
    /// In the order registered.
    pub(crate) components: Vec<ComponentAccess>,
    pub(crate) sources: Vec<EventSource>,
    /// In the order registered.
    pub(crate) events: Vec<EventType>,
    /// In the order registered.
    pub(crate) libraries: Vec<RegisteredLibrary>,
}

/// A library, and the side whose scripts see it.
pub(crate) struct RegisteredLibrary {
    /// The side's [`NAME`](Side::NAME).
    pub(crate) side: &'static str,
    pub(crate) library: &'static Library,
}

impl ApiContents {
    /// The component named `name` in scripts, if one is.
    pub(crate) fn component(&self, name: &str) -> Option<&ComponentAccess> {
        self.components
            .iter()
            .find(|component| component.name == name)
    }
}

impl ScriptApi {
    /// What the scripts see, shared with a virtual machine for one run.
    pub(crate) fn contents(&self) -> Arc<ApiContents> {
        Arc::clone(&self.contents)
    }

    fn contents_mut(&mut self) -> &mut ApiContents {
        Arc::get_mut(&mut self.contents).expect("scripts hold the API only while they run")
    }
}

/// Makes the component `C` known to scripts, under its [`NAME`](ScriptComponent::NAME); registering it again
/// changes nothing.
///
/// Register components while setting the app up: a script reads the globals it names once, when its file runs.
///
/// # Panics
///
/// If another component or a library is registered under the same name: a bug in the calling code.
pub fn register_component<C: ScriptComponent>(world: &mut World) {
    let contents = api_mut(world);
    if let Some(known) = contents.component(C::NAME) {
        assert!(
            known.is::<C>(),
            "two components are exposed to scripts as `{}`",
            C::NAME
        );
        return;
    }
    assert!(
        !contents
            .libraries
            .iter()
            .any(|known| known.library.name == C::NAME),
        "two globals are exposed to scripts as `{}`",
        C::NAME
    );
    contents.components.push(ComponentAccess::of::<C>());
}

/// Makes events known to scripts: `source` reports them at each tick, before the simulation's scripts run, and
/// `types` describes them for the type definitions. Registering events again (by their names) changes nothing.
pub fn register_events(world: &mut World, source: EventSource, types: &[EventType]) {
    let contents = api_mut(world);
    let is_known = |event: &EventType| contents.events.iter().any(|known| known.name == event.name);
    if !types.is_empty() && types.iter().all(is_known) {
        return;
    }
    contents.sources.push(source);
    contents.events.extend_from_slice(types);
}

/// Gives the scripts of side `S` the global table `library`: `audio`, whose functions they call. Registering it
/// again changes nothing.
///
/// Register libraries while setting the app up: a script reads the globals it names once, when its file runs.
///
/// # Panics
///
/// If another library or a component is registered under the same name: a bug in the calling code.
pub fn register_library<S: Side>(world: &mut World, library: &'static Library) {
    let contents = api_mut(world);
    if contents
        .libraries
        .iter()
        .any(|known| known.side == S::NAME && std::ptr::eq(known.library, library))
    {
        return;
    }
    assert!(
        contents.component(library.name).is_none()
            && !contents
                .libraries
                .iter()
                .any(|known| known.side == S::NAME && known.library.name == library.name),
        "two globals are exposed to scripts as `{}`",
        library.name
    );
    contents.libraries.push(RegisteredLibrary {
        side: S::NAME,
        library,
    });
}

/// The contents of the world's [`ScriptApi`], added if it lacks one.
fn api_mut(world: &mut World) -> &mut ApiContents {
    if world.resource::<ScriptApi>().is_none() {
        world.insert_resource(ScriptApi::default());
    }
    world
        .resource_mut::<ScriptApi>()
        .expect("inserted above")
        .contents_mut()
}
