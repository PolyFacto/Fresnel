//! What queries and systems read and write: the data the scheduler compares to decide which systems may run at
//! the same time.

use crate::component::ComponentId;
use crate::resource::ResourceId;

/// The ids of what something reads and of what it writes.
///
/// `pub` only because queries report their components through it, in their sealed traits: its module is
/// private, so it cannot be named outside the crate.
#[derive(Clone, Debug)]
pub struct Access<Id> {
    read: Vec<Id>,
    written: Vec<Id>,
}

impl<Id> Default for Access<Id> {
    fn default() -> Self {
        Self {
            read: Vec::new(),
            written: Vec::new(),
        }
    }
}

impl<Id: Copy + Eq> Access<Id> {
    pub(crate) fn add_read(&mut self, id: Id) {
        self.read.push(id);
    }

    pub(crate) fn add_write(&mut self, id: Id) {
        self.written.push(id);
    }

    /// Every id read or written, as many times as it was added.
    pub(crate) fn named(&self) -> impl Iterator<Item = Id> {
        self.read.iter().chain(&self.written).copied()
    }

    /// An id that one side writes and the other reads or writes, if any: the two cannot use their data at the
    /// same time.
    pub(crate) fn conflict_with(&self, other: &Self) -> Option<Id> {
        let writes_what_reads = |writer: &Self, reader: &Self| {
            writer
                .written
                .iter()
                .copied()
                .find(|written| reader.named().any(|named| named == *written))
        };
        writes_what_reads(self, other).or_else(|| writes_what_reads(other, self))
    }

    /// Adds everything `other` reads and writes.
    pub(crate) fn extend(&mut self, other: &Self) {
        self.read.extend_from_slice(&other.read);
        self.written.extend_from_slice(&other.written);
    }
}

/// A conflict between two accesses: a component or a resource.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Conflict {
    Component(ComponentId),
    Resource(ResourceId),
}

/// What a system, or one of its parameters, reads and writes.
///
/// `pub` only because system parameters report their access through it, in their sealed traits: its module is
/// private, so it cannot be named outside the crate.
#[derive(Clone, Debug, Default)]
pub struct SystemAccess {
    pub(crate) components: Access<ComponentId>,
    pub(crate) resources: Access<ResourceId>,
}

impl SystemAccess {
    /// What both sides use and at least one writes, if anything: the two cannot run at the same time.
    pub(crate) fn conflict_with(&self, other: &Self) -> Option<Conflict> {
        self.components
            .conflict_with(&other.components)
            .map(Conflict::Component)
            .or_else(|| {
                self.resources
                    .conflict_with(&other.resources)
                    .map(Conflict::Resource)
            })
    }

    /// Adds everything `other` reads and writes.
    pub(crate) fn extend(&mut self, other: &Self) {
        self.components.extend(&other.components);
        self.resources.extend(&other.resources);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An access reading `read` and writing `written`.
    fn access(read: &[u32], written: &[u32]) -> Access<u32> {
        let mut access = Access::default();
        read.iter().for_each(|&id| access.add_read(id));
        written.iter().for_each(|&id| access.add_write(id));
        access
    }

    #[test]
    fn readers_do_not_conflict() {
        assert_eq!(
            access(&[1, 2], &[]).conflict_with(&access(&[1, 2], &[])),
            None
        );
    }

    #[test]
    fn a_writer_conflicts_with_readers_and_writers_of_its_ids() {
        let writer = access(&[], &[2]);
        assert_eq!(writer.conflict_with(&access(&[1, 2], &[])), Some(2));
        assert_eq!(access(&[1, 2], &[]).conflict_with(&writer), Some(2));
        assert_eq!(writer.conflict_with(&access(&[], &[2])), Some(2));
    }

    #[test]
    fn writers_of_different_ids_do_not_conflict() {
        assert_eq!(access(&[3], &[1]).conflict_with(&access(&[3], &[2])), None);
    }
}
