//! Components and helpers shared by the integration tests.
//!
//! Sizes are smaller under Miri, which runs code much more slowly.

use std::num::NonZeroUsize;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use fresnel_ecs::Component;
use fresnel_jobs::JobSystem;

/// `normal`, or `miri` when running under Miri.
pub(crate) const fn scaled(normal: usize, miri: usize) -> usize {
    if cfg!(miri) { miri } else { normal }
}

/// A job system with `worker_count` workers.
pub(crate) fn pool(worker_count: usize) -> JobSystem {
    let worker_count = NonZeroUsize::new(worker_count).expect("tests ask for at least one worker");
    JobSystem::with_worker_count(worker_count).expect("the test machine can create threads")
}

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
