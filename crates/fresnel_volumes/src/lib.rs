//! Volumes of the Fresnel engine (`docs/architecture/volumes.md`, ADR 0080).
//!
//! A [`Volume`] is a component: a [`VolumeShape`] (a turned box, a cylinder, a sphere, or everywhere) at its
//! entity's `Position`, with a blend margin beyond it and a priority. What it brings is other components on the
//! same entity (`PostProcess`, `Fog`, later a reverb), each field optional: this crate knows shapes and weights,
//! never what volumes carry.
//!
//! Each frame, the presentation weighs every volume at the [`VolumeReference`] (the camera's target, or an entity)
//! into the [`VolumeWeights`] resource: those weighing something, in the order they apply, without allocating.
//! Each user then blends its own component ([`VolumeWeights::blend`], [`VolumeEffect`]): each field from its
//! default, moved by each volume naming it towards its value, by its weight.
//!
//! [`add_volumes`] adds them to an app, with the scene files' and scripts' knowledge of them; `fresnel_render`
//! calls it, which gives it the camera's target. Trigger zones, the simulation's, stay apart (`fresnel_physics`).

#![forbid(unsafe_code)]

mod blend;
mod reference;
mod scene;
mod scripting;
mod shape;
mod system;
mod volume;
mod weights;

pub use blend::{Mix, VolumeEffect, mix_field};
pub use reference::VolumeReference;
pub use scene::{SavedVolume, SavedVolumeShape};
pub use shape::{VolumeShape, heading_axes};
pub use system::add_volumes;
pub use volume::Volume;
pub use weights::{VolumeWeight, VolumeWeights};

/// Counts the allocations of the tests that check weighing never allocates once warm.
#[cfg(test)]
#[global_allocator]
static ALLOCATOR: fresnel_core::allocation_count::CountingAllocator =
    fresnel_core::allocation_count::CountingAllocator;
