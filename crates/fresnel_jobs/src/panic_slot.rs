//! The first panic of a group of jobs, kept to be resumed on the thread that waits for the group.

use std::any::Any;
use std::panic;
use std::ptr;
use std::sync::atomic::{AtomicPtr, Ordering};

/// What a panic carries, as returned by `catch_unwind`.
pub(crate) type PanicPayload = Box<dyn Any + Send>;

/// Holds the first panic stored into it; later ones are dropped. Lock-free: storing is one compare-and-swap.
#[derive(Debug)]
pub(crate) struct PanicSlot {
    /// Null, or a payload from `Box::into_raw`, owned by the slot.
    payload: AtomicPtr<PanicPayload>,
}

impl PanicSlot {
    pub(crate) const fn new() -> Self {
        Self {
            payload: AtomicPtr::new(ptr::null_mut()),
        }
    }

    /// Whether a panic has been stored.
    pub(crate) fn is_set(&self) -> bool {
        !self.payload.load(Ordering::Relaxed).is_null()
    }

    /// Keeps `payload` if no panic was stored yet, drops it otherwise.
    pub(crate) fn store(&self, payload: PanicPayload) {
        let boxed = Box::into_raw(Box::new(payload));
        if self
            .payload
            .compare_exchange(ptr::null_mut(), boxed, Ordering::AcqRel, Ordering::Relaxed)
            .is_err()
        {
            // SAFETY: `boxed` was not published, so it is still uniquely owned here.
            drop(unsafe { Box::from_raw(boxed) });
        }
    }

    /// Resumes the stored panic on the calling thread, if any. Called once every job of the group is done.
    pub(crate) fn resume_if_set(&self) {
        let boxed = self.payload.swap(ptr::null_mut(), Ordering::Acquire);
        if !boxed.is_null() {
            // SAFETY: a non-null payload comes from `store`'s `Box::into_raw`, and the swap took it out.
            panic::resume_unwind(*unsafe { Box::from_raw(boxed) });
        }
    }
}

impl Drop for PanicSlot {
    fn drop(&mut self) {
        let boxed = *self.payload.get_mut();
        if !boxed.is_null() {
            // SAFETY: as in `resume_if_set`; the slot is being dropped, so nothing else reads it.
            drop(unsafe { Box::from_raw(boxed) });
        }
    }
}

#[cfg(all(test, not(loom)))]
mod tests {
    use super::*;

    fn payload(message: &'static str) -> PanicPayload {
        Box::new(message)
    }

    #[test]
    fn first_panic_is_resumed() {
        let slot = PanicSlot::new();
        assert!(!slot.is_set());
        slot.store(payload("first"));
        slot.store(payload("second"));
        assert!(slot.is_set());
        let resumed = panic::catch_unwind(|| slot.resume_if_set()).expect_err("a panic is stored");
        assert_eq!(resumed.downcast_ref::<&str>(), Some(&"first"));
        assert!(!slot.is_set(), "resuming takes the panic out");
    }

    #[test]
    fn empty_slot_resumes_nothing() {
        PanicSlot::new().resume_if_set();
    }
}
