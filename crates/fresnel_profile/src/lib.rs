//! Instrumentation of the Fresnel engine for the [Tracy](https://github.com/wolfpld/tracy)
//! profiler: zones, frames and thread names.
//!
//! The instrumentation is sent to Tracy only when the `tracy` feature is enabled. Without it,
//! [`zone!`] expands to nothing, [`zone_named`], [`mark_frame`] and [`set_thread_name`] are empty,
//! and the Tracy client is not even built: the instrumentation costs nothing.
//!
//! How to profile a program with Tracy is described in `docs/engine/procedures/profile.md`.
//!
//! # Examples
//!
//! ```
//! fn run_tick() {
//!     fresnel_profile::zone!("tick");
//!     // The work of the tick, measured until the end of the function.
//! }
//!
//! run_tick();
//! fresnel_profile::mark_frame();
//! ```

/// Re-exports used by the expansion of the macros of this crate. Not part of its API.
#[cfg(feature = "tracy")]
#[doc(hidden)]
pub mod __private {
    pub use tracy_client;
}

/// Measures a zone, from this line to the end of the enclosing block.
///
/// The name is a string literal, shown in Tracy along with the file and the line of the zone.
/// Zones nest: a zone opened inside another one shows up under it. The macro is a statement of its
/// own and holds the zone itself, so the zone cannot be closed early by mistake.
///
/// # Examples
///
/// ```
/// fn update() {
///     fresnel_profile::zone!("update");
///     for _ in 0..4 {
///         fresnel_profile::zone!("step");
///         // Each step shows up under `update`.
///     }
/// }
/// # update();
/// ```
#[cfg(feature = "tracy")]
#[macro_export]
macro_rules! zone {
    ($name:literal) => {
        let _fresnel_profile_zone = $crate::__private::tracy_client::span!($name);
    };
}

/// Measures a zone, from this line to the end of the enclosing block.
///
/// The name is a string literal, shown in Tracy along with the file and the line of the zone.
/// Zones nest: a zone opened inside another one shows up under it. The macro is a statement of its
/// own and holds the zone itself, so the zone cannot be closed early by mistake.
///
/// # Examples
///
/// ```
/// fn update() {
///     fresnel_profile::zone!("update");
///     for _ in 0..4 {
///         fresnel_profile::zone!("step");
///         // Each step shows up under `update`.
///     }
/// }
/// # update();
/// ```
#[cfg(not(feature = "tracy"))]
#[macro_export]
macro_rules! zone {
    ($name:literal) => {};
}

/// Measures a zone named at run time, such as a system of the ECS, until the returned [`Zone`] is
/// dropped.
///
/// Shown in Tracy like a zone of [`zone!`], along with the file and the line of the call. Tracy
/// copies the name each time, so [`zone!`] is the cheaper choice when the name is a literal.
///
/// # Examples
///
/// ```
/// fn run_system(name: &str) {
///     let _zone = fresnel_profile::zone_named(name);
///     // The work of the system, measured until `_zone` is dropped.
/// }
/// # run_system("apply_gravity");
/// ```
#[inline]
#[track_caller]
#[must_use = "the zone ends as soon as the guard is dropped"]
pub fn zone_named(name: &str) -> Zone {
    #[cfg(feature = "tracy")]
    {
        let location = std::panic::Location::caller();
        Zone {
            _span: tracy_client::Client::running().map(|client| {
                client.span_alloc(Some(name), "", location.file(), location.line(), 0)
            }),
        }
    }
    #[cfg(not(feature = "tracy"))]
    {
        let _ = name;
        Zone {}
    }
}

/// A zone opened by [`zone_named`], which ends when it is dropped.
pub struct Zone {
    /// The zone in Tracy, if the client runs.
    #[cfg(feature = "tracy")]
    _span: Option<tracy_client::Span>,
}

/// Marks the end of a frame: Tracy splits the timeline into frames at each mark.
///
/// Called once per frame, by the thread that drives the frames.
#[inline]
pub fn mark_frame() {
    #[cfg(feature = "tracy")]
    tracy_client::frame_mark();
}

/// Names the calling thread in Tracy, for example `worker 3`.
///
/// Called once, at the start of the thread.
#[inline]
pub fn set_thread_name(name: &str) {
    #[cfg(feature = "tracy")]
    if let Some(client) = tracy_client::Client::running() {
        client.set_thread_name(name);
    }
    #[cfg(not(feature = "tracy"))]
    let _ = name;
}
