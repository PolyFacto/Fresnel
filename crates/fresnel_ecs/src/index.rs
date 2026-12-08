//! Conversion of in-memory indices to the 32-bit indices stored in ids and locations.

/// `index` as a `u32`, for ids and locations stored on 32 bits to keep them compact.
///
/// # Panics
///
/// If `index` does not fit: more than `u32::MAX` entities, components or archetypes, far beyond what memory holds.
pub(crate) fn to_u32(index: usize, what: &str) -> u32 {
    u32::try_from(index).unwrap_or_else(|_| panic!("a world holds at most u32::MAX {what}"))
}
