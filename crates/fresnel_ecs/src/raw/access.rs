//! Accesses: what a system reads and writes, which tells the schedule which systems can run at
//! the same time.

use std::any::{TypeId, type_name};

/// A type read or written by a system, with its name for panic messages.
#[derive(Clone, Copy)]
struct Accessed {
    id: TypeId,
    name: &'static str,
}

/// The types one kind of data, components or resources, is accessed through.
#[derive(Default)]
struct Accesses {
    reads: Vec<Accessed>,
    writes: Vec<Accessed>,
}

impl Accesses {
    /// Adds a read of `T`.
    ///
    /// # Panics
    ///
    /// Panics if `T` is already written.
    fn read<T: 'static>(&mut self, system: &str) {
        let accessed = Accessed::of::<T>();
        assert!(
            !contains(&self.writes, accessed.id),
            "the system `{system}` both reads and writes `{}`",
            accessed.name
        );
        self.reads.push(accessed);
    }

    /// Adds a write of `T`.
    ///
    /// # Panics
    ///
    /// Panics if `T` is already read or written.
    fn write<T: 'static>(&mut self, system: &str) {
        let accessed = Accessed::of::<T>();
        assert!(
            !contains(&self.reads, accessed.id),
            "the system `{system}` both reads and writes `{}`",
            accessed.name
        );
        assert!(
            !contains(&self.writes, accessed.id),
            "the system `{system}` writes `{}` twice",
            accessed.name
        );
        self.writes.push(accessed);
    }

    /// Whether one of `self` and `other` writes a type that the other reads or writes.
    fn conflicts_with(&self, other: &Self) -> bool {
        self.writes.iter().any(|accessed| {
            contains(&other.reads, accessed.id) || contains(&other.writes, accessed.id)
        }) || self
            .reads
            .iter()
            .any(|accessed| contains(&other.writes, accessed.id))
    }
}

impl Accessed {
    fn of<T: 'static>() -> Self {
        Self {
            id: TypeId::of::<T>(),
            name: type_name::<T>(),
        }
    }
}

/// Whether `accesses` holds the type `id`.
fn contains(accesses: &[Accessed], id: TypeId) -> bool {
    accesses.iter().any(|accessed| accessed.id == id)
}

/// The components and the resources a system reads and writes.
///
/// Types are named by their type identifier rather than by their identifier in a world, so that
/// the access of a system does not depend on the world it runs on. A system borrows each value it
/// writes once: it cannot also read it, or write it twice. `pub` only so that the sealed traits of
/// the crate can name it: the module is private.
pub struct Access {
    /// The name of the system, for panic messages.
    system: &'static str,
    components: Accesses,
    resources: Accesses,
}

impl Access {
    /// The access of the system `system`, which reads and writes nothing yet.
    pub(crate) fn new(system: &'static str) -> Self {
        Self {
            system,
            components: Accesses::default(),
            resources: Accesses::default(),
        }
    }

    /// Adds a read of the component `C`.
    ///
    /// # Panics
    ///
    /// Panics if the system already writes `C`.
    pub(crate) fn read_component<C: 'static>(&mut self) {
        self.components.read::<C>(self.system);
    }

    /// Adds a write of the component `C`.
    ///
    /// # Panics
    ///
    /// Panics if the system already reads or writes `C`.
    pub(crate) fn write_component<C: 'static>(&mut self) {
        self.components.write::<C>(self.system);
    }

    /// Adds a read of the resource `R`.
    ///
    /// # Panics
    ///
    /// Panics if the system already writes `R`.
    pub(crate) fn read_resource<R: 'static>(&mut self) {
        self.resources.read::<R>(self.system);
    }

    /// Adds a write of the resource `R`.
    ///
    /// # Panics
    ///
    /// Panics if the system already reads or writes `R`.
    pub(crate) fn write_resource<R: 'static>(&mut self) {
        self.resources.write::<R>(self.system);
    }

    /// Whether the two systems cannot run at the same time: one of them writes a component or a
    /// resource that the other reads or writes.
    pub(crate) fn conflicts_with(&self, other: &Self) -> bool {
        self.components.conflicts_with(&other.components)
            || self.resources.conflicts_with(&other.resources)
    }
}
