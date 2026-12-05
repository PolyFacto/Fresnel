//! Entities: the handles that name the things of a world, and the allocator that tracks where
//! each of them is stored.

/// A thing of a [`World`](crate::World), which components are attached to.
///
/// An entity is a handle: an index, reused once the entity is despawned, and a generation, which
/// changes each time the index is reused. A handle kept after its entity was despawned therefore
/// never names the entity that reuses its index: the world treats it as despawned.
///
/// Handles are only made by [`World::spawn`](crate::World::spawn), and are only meaningful for
/// the world that made them.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Entity {
    index: u32,
    generation: u32,
}

impl Entity {
    /// The index of the entity, reused by a later entity once this one is despawned.
    #[must_use]
    pub fn index(self) -> u32 {
        self.index
    }

    /// The generation of the entity, which tells it apart from the other entities that used or
    /// will use the same index.
    #[must_use]
    pub fn generation(self) -> u32 {
        self.generation
    }
}

/// Where the components of an entity are stored: a row of an archetype.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Location {
    archetype: u32,
    row: u32,
}

impl Location {
    pub(crate) fn new(archetype: usize, row: usize) -> Self {
        Self {
            archetype: to_u32(archetype),
            row: to_u32(row),
        }
    }

    pub(crate) fn archetype(self) -> usize {
        self.archetype as usize
    }

    pub(crate) fn row(self) -> usize {
        self.row as usize
    }
}

/// One index of the allocator.
#[derive(Clone, Copy)]
struct Slot {
    /// The generation of the entity that holds the index, or of the next one if it is free.
    generation: u32,
    /// Where the entity is stored, or `None` if the index is free.
    location: Option<Location>,
}

/// The allocator of the entities of a world, and the location of each living entity.
///
/// Entities are named by index into a single array, so that finding where an entity is stored
/// costs one array access.
#[derive(Default)]
pub(crate) struct Entities {
    slots: Vec<Slot>,
    /// Free indices, reused last in, first out.
    free: Vec<u32>,
}

impl Entities {
    /// Makes a new entity, stored at `location`.
    pub(crate) fn alloc(&mut self, location: Location) -> Entity {
        if let Some(index) = self.free.pop() {
            let slot = &mut self.slots[index as usize];
            slot.location = Some(location);
            Entity {
                index,
                generation: slot.generation,
            }
        } else {
            let index = to_u32(self.slots.len());
            self.slots.push(Slot {
                generation: 0,
                location: Some(location),
            });
            Entity {
                index,
                generation: 0,
            }
        }
    }

    /// Frees `entity`, and returns where it was stored, or `None` if it was not alive.
    pub(crate) fn free(&mut self, entity: Entity) -> Option<Location> {
        let slot = self.slots.get_mut(entity.index as usize)?;
        if slot.generation != entity.generation {
            return None;
        }
        let location = slot.location.take()?;
        // After 2^32 reuses of one index, a handle kept all along would name the new entity
        // again: no game keeps a handle that long.
        slot.generation = slot.generation.wrapping_add(1);
        self.free.push(entity.index);
        Some(location)
    }

    /// Where `entity` is stored, or `None` if it is not alive.
    pub(crate) fn location(&self, entity: Entity) -> Option<Location> {
        let slot = self.slots.get(entity.index as usize)?;
        if slot.generation == entity.generation {
            slot.location
        } else {
            None
        }
    }

    /// Records that the living `entity` is now stored at `location`.
    pub(crate) fn set_location(&mut self, entity: Entity, location: Location) {
        let slot = &mut self.slots[entity.index as usize];
        debug_assert!(
            slot.generation == entity.generation && slot.location.is_some(),
            "only living entities move"
        );
        slot.location = Some(location);
    }

    /// The number of living entities.
    pub(crate) fn len(&self) -> usize {
        self.slots.len() - self.free.len()
    }

    /// The number of indices ever used, living or free: every entity index is below it.
    pub(crate) fn index_count(&self) -> usize {
        self.slots.len()
    }

    /// Makes `self` a copy of `src`, reusing the memory of `self`.
    pub(crate) fn copy_from(&mut self, src: &Self) {
        self.slots.clone_from(&src.slots);
        self.free.clone_from(&src.free);
    }

    /// Frees every living entity, without regard to where it was stored.
    pub(crate) fn free_all(&mut self) {
        for (index, slot) in self.slots.iter_mut().enumerate() {
            if slot.location.take().is_some() {
                slot.generation = slot.generation.wrapping_add(1);
                self.free.push(to_u32(index));
            }
        }
    }
}

/// Converts an index of the storage to the `u32` that holds it.
///
/// # Panics
///
/// Panics if `value` does not fit in a `u32`: a world holds fewer than 2^32 entities.
fn to_u32(value: usize) -> u32 {
    u32::try_from(value).expect("a world holds fewer than 2^32 entities and archetypes")
}
