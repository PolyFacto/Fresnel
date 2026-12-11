//! Tags: names scripts find entities by.

use fresnel_assets::{SaveProblem, SceneComponent, SceneLoadContext, SceneSaveContext};
use fresnel_ecs::Component;

use crate::component::{ComponentDescription, ScriptComponent};

/// Names given to an entity, a component: scripts find the entities holding a tag with `world.tagged("torch")`.
/// Written `Tags: ["torch", "start"]` in scene files.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tags(pub Vec<String>);

impl Component for Tags {}

impl ScriptComponent for Tags {
    const NAME: &'static str = "Tags";

    fn describe(description: &mut ComponentDescription<Self>) {
        description.value(|tags| tags.0.clone(), |tags, names| tags.0 = names, Tags);
    }
}

impl SceneComponent for Tags {
    const NAME: &'static str = "Tags";
    type Saved = Vec<String>;

    fn from_saved(saved: Vec<String>, _: &mut SceneLoadContext<'_>) -> Self {
        Self(saved)
    }

    fn to_saved(&self, _: &SceneSaveContext<'_>) -> Result<Vec<String>, SaveProblem> {
        Ok(self.0.clone())
    }
}
