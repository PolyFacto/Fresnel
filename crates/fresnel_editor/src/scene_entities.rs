//! The open scene's entities in a frame: each with its number in the scene's file, the editor's name for it, and
//! the world's.

use fresnel_assets::SceneSpawner;
use fresnel_ecs::{Entity, World};

use crate::document::Document;

/// The open scene's entities, by number, gathered once a frame.
#[derive(Debug, Default)]
pub(crate) struct SceneEntities {
    /// Sorted by number. Kept from frame to frame: once it fits the scene, gathering allocates nothing.
    by_number: Vec<(u32, Entity)>,
}

impl SceneEntities {
    /// Gathers the entities the open scene of `document` spawned in `world`: none before it spawned.
    pub(crate) fn gather(&mut self, world: &World, document: &Document) {
        self.by_number.clear();
        let Some((scene, _)) = document.scene() else {
            return;
        };
        if let Some(spawner) = world.resource::<SceneSpawner>() {
            self.by_number.extend(spawner.numbered(scene));
        }
    }

    /// The entities `by_number`, sorted by number.
    #[cfg(test)]
    pub(crate) fn from_numbered(by_number: Vec<(u32, Entity)>) -> Self {
        Self { by_number }
    }

    /// Each entity with its number, by number.
    pub(crate) fn iter(&self) -> impl Iterator<Item = (u32, Entity)> + '_ {
        self.by_number.iter().copied()
    }

    /// The entity numbered `number`.
    pub(crate) fn entity(&self, number: u32) -> Option<Entity> {
        self.by_number
            .binary_search_by_key(&number, |(number, _)| *number)
            .ok()
            .map(|found| self.by_number[found].1)
    }

    /// The number of the scene's entity of index `index` in the world ([`Entity::index`]), if it is one of the
    /// scene's: no two live entities share an index.
    pub(crate) fn number_of_index(&self, index: u32) -> Option<u32> {
        self.by_number
            .iter()
            .find(|(_, entity)| entity.index() == index)
            .map(|(number, _)| *number)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entities_are_found_by_number_and_by_index() {
        let mut world = World::new();
        let (first, second) = (world.spawn(()), world.spawn(()));
        let entities = SceneEntities::from_numbered(vec![(2, first), (7, second)]);
        assert_eq!(entities.entity(7), Some(second));
        assert_eq!(entities.entity(3), None);
        assert_eq!(entities.number_of_index(first.index()), Some(2));
        let stranger = world.spawn(());
        assert_eq!(entities.number_of_index(stranger.index()), None);
    }
}
