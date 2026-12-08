//! Components shared by the integration tests.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use fresnel_ecs::Component;

/// A component holding a value, to check it survives moves between archetypes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Position {
    pub(crate) x_m: f32,
    pub(crate) y_m: f32,
}
impl Component for Position {}

/// A second component, of another type and size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Health(pub(crate) u32);
impl Component for Health {}

/// A third component, a single byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Team(pub(crate) u8);
impl Component for Team {}

/// A zero-sized component (tag).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Frozen;
impl Component for Frozen {}

/// A position whose coordinates are both `value`.
pub(crate) fn position(value: f32) -> Position {
    Position {
        x_m: value,
        y_m: value,
    }
}

/// A component that counts how many times it was dropped, in a counter shared by its clones.
#[derive(Debug, Clone, Default)]
pub(crate) struct DropCounter(Arc<AtomicUsize>);
impl Component for DropCounter {}

impl DropCounter {
    /// How many values sharing this counter were dropped so far.
    pub(crate) fn drops(&self) -> usize {
        self.0.load(Ordering::Relaxed)
    }
}

impl Drop for DropCounter {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}
