//! A scene component for the scenes' tests.

use crate::{SaveProblem, SceneComponent, SceneLoadContext, SceneSaveContext};

/// A component scene files write as a number: `Health: 3`.
#[derive(Debug, PartialEq)]
pub(super) struct Health(pub(super) u32);

impl fresnel_ecs::Component for Health {}

impl SceneComponent for Health {
    const NAME: &'static str = "Health";
    type Saved = u32;

    fn from_saved(saved: u32, _: &mut SceneLoadContext) -> Self {
        Self(saved)
    }

    fn to_saved(&self, _: &SceneSaveContext) -> Result<u32, SaveProblem> {
        Ok(self.0)
    }
}
