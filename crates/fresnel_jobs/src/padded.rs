//! Padding that keeps a value alone on its cache line.

use std::ops::Deref;

/// A value aligned to 128 bytes, so that it never shares a cache line with a value written by
/// another thread (false sharing).
///
/// 128 rather than 64: x86 CPUs prefetch cache lines in pairs, so two values 64 bytes apart still
/// slow each other down.
#[repr(align(128))]
pub(crate) struct CachePadded<T>(pub(crate) T);

impl<T> Deref for CachePadded<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.0
    }
}
