//! Entities: generational handles, and the allocator that maps them to their location in the storage.

use std::fmt;
use std::num::NonZeroU32;

use crate::archetype::ArchetypeId;
use crate::index::to_u32;

/// A handle to an entity of a [`World`](crate::World).
///
/// It is an index (the entity's slot) and a generation (how many times the slot was reused). When an entity is
/// despawned, its slot's generation changes: every handle to it becomes stale, and the world rejects it, even
/// once the slot holds a new entity. Handles are small (8 bytes, and so is `Option<Entity>`) and `Copy`: store
/// them in components to link entities.
///
/// The order between handles (by index, then generation) carries no meaning beyond being stable: use it to
/// sort entities into a deterministic order.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Entity {
    index: u32,
    generation: NonZeroU32,
}

impl Entity {
    /// The entity's slot in its world: no other live entity of the world has it, but an entity spawned after
    /// this one is despawned may. Live entities sort by index as they sort by handle: a compact key to sort them
    /// into a deterministic order.
    #[must_use]
    pub fn index(self) -> u32 {
        self.index
    }

    /// How many times the entity's slot was reused before it, plus one: two handles with the same index and
    /// different generations name different entities, at most one of them alive.
    #[must_use]
    pub fn generation(self) -> u32 {
        self.generation.get()
    }

    /// The slot of this entity in its world's allocator.
    fn slot(self) -> usize {
        self.index as usize
    }
}

impl fmt::Display for Entity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}v{}", self.index, self.generation)
    }
}

impl fmt::Debug for Entity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Entity({self})")
    }
}

/// Where a live entity's components are: its archetype, and its row in that archetype's table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Location {
    archetype: ArchetypeId,
    row: u32,
}

impl Location {
    pub(crate) fn new(archetype: ArchetypeId, row: usize) -> Self {
        Self {
            archetype,
            row: to_u32(row, "entities"),
        }
    }

    pub(crate) fn archetype(self) -> ArchetypeId {
        self.archetype
    }

    pub(crate) fn row(self) -> usize {
        self.row as usize
    }
}

/// One slot of the allocator: the generation of its current (or next) entity, and where that entity is.
#[derive(Clone, Copy)]
struct Slot {
    generation: NonZeroU32,
    /// `None` while the slot is free.
    location: Option<Location>,
}

/// Allocates entity handles, recycles their slots, and maps live entities to their [`Location`].
#[derive(Default)]
pub(crate) struct Entities {
    slots: Vec<Slot>,
    /// Free slots, reused last freed first.
    free: Vec<u32>,
    alive: usize,
}

impl Entities {
    /// A new entity, stored at `location`. Reuses a free slot when there is one.
    pub(crate) fn alloc(&mut self, location: Location) -> Entity {
        self.alive += 1;
        if let Some(index) = self.free.pop() {
            let slot = &mut self.slots[index as usize];
            slot.location = Some(location);
            return Entity {
                index,
                generation: slot.generation,
            };
        }
        let index = to_u32(self.slots.len(), "entities");
        let generation = NonZeroU32::MIN;
        self.slots.push(Slot {
            generation,
            location: Some(location),
        });
        Entity { index, generation }
    }

    /// Frees `entity`'s slot and returns where the entity was, or `None` if it is not alive.
    ///
    /// The slot's generation changes, so every handle to `entity` becomes stale. A slot whose generation cannot
    /// change any more (after `u32::MAX` entities) is retired instead of reused, so a stale handle can never
    /// match a new entity.
    pub(crate) fn free(&mut self, entity: Entity) -> Option<Location> {
        let location = self.location(entity)?;
        let slot = &mut self.slots[entity.slot()];
        slot.location = None;
        if let Some(next) = slot.generation.checked_add(1) {
            slot.generation = next;
            self.free.push(entity.index);
        }
        self.alive -= 1;
        Some(location)
    }

    /// Where `entity` is stored, or `None` if it is not alive.
    pub(crate) fn location(&self, entity: Entity) -> Option<Location> {
        let slot = self.slots.get(entity.slot())?;
        if slot.generation == entity.generation {
            slot.location
        } else {
            None
        }
    }

    /// The live entity in slot `index`, if any.
    pub(crate) fn live_at(&self, index: u32) -> Option<Entity> {
        let slot = self.slots.get(index as usize)?;
        slot.location.map(|_| Entity {
            index,
            generation: slot.generation,
        })
    }

    /// Records that the live `entity` is now stored at `location`.
    pub(crate) fn set_location(&mut self, entity: Entity, location: Location) {
        let slot = &mut self.slots[entity.slot()];
        debug_assert!(
            slot.generation == entity.generation && slot.location.is_some(),
            "only live entities move"
        );
        slot.location = Some(location);
    }

    /// Number of live entities.
    pub(crate) fn len(&self) -> usize {
        self.alive
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn location() -> Location {
        Location::new(ArchetypeId::FIRST, 0)
    }

    #[test]
    fn live_entities_sort_by_index_as_by_handle() {
        let mut entities = Entities::default();
        let handles: Vec<Entity> = (0..4).map(|_| entities.alloc(location())).collect();
        entities.free(handles[1]);
        let mut live = vec![
            handles[3],
            entities.alloc(location()),
            handles[0],
            handles[2],
        ];
        let mut by_index = live.clone();
        by_index.sort_by_key(|entity| entity.index());
        live.sort();
        assert_eq!(by_index, live);
    }

    #[test]
    fn freed_slot_is_reused_with_a_new_generation() {
        let mut entities = Entities::default();
        let first = entities.alloc(location());
        entities.free(first);
        let second = entities.alloc(location());
        assert_eq!(first.index, second.index);
        assert_ne!(first.generation, second.generation);
        assert_eq!(entities.location(first), None);
        assert_eq!(entities.location(second), Some(location()));
    }

    #[test]
    fn a_slot_gives_its_live_entity_only() {
        let mut entities = Entities::default();
        let first = entities.alloc(location());
        assert_eq!(entities.live_at(first.index), Some(first));
        entities.free(first);
        assert_eq!(entities.live_at(first.index), None);
        let second = entities.alloc(location());
        assert_eq!(entities.live_at(first.index), Some(second));
        assert_eq!(second.generation(), first.generation() + 1);
        assert_eq!(entities.live_at(second.index + 1), None);
    }

    #[test]
    fn slot_with_exhausted_generations_is_retired() {
        let mut entities = Entities::default();
        let entity = entities.alloc(location());
        entities.slots[entity.slot()].generation = NonZeroU32::MAX;
        let last = Entity {
            generation: NonZeroU32::MAX,
            ..entity
        };
        assert_eq!(entities.free(last), Some(location()));
        assert_eq!(entities.location(last), None);
        let next = entities.alloc(location());
        assert_ne!(next.index, last.index, "a retired slot is never reused");
    }

    #[test]
    fn option_of_entity_is_as_small_as_entity() {
        assert_eq!(size_of::<Option<Entity>>(), size_of::<Entity>());
    }
}
