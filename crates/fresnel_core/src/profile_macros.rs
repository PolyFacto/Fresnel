//! Profiling macros, exported at the crate root.
//!
//! They exist with and without the `profiling` feature, so call sites never need a `cfg`. Without the feature
//! they expand to nothing that runs: arguments are type-checked but never evaluated.

/// Measures the time from this point to the end of the enclosing block as a timing zone named `name`.
///
/// Zones nest: a zone opened while another is open on the same thread is recorded as its child. Each thread
/// records its own zones; `profile::collect_frame` gathers them.
/// `name` must be a `&'static str`, by convention `crate_area.what` (e.g. `"ecs.update"`).
///
/// ```
/// fn update_physics() {
///     fresnel_core::profile_scope!("physics.update");
///     {
///         fresnel_core::profile_scope!("physics.broadphase");
///         // ... measured as a child of `physics.update`.
///     }
/// }
/// # update_physics();
/// ```
#[macro_export]
macro_rules! profile_scope {
    ($name:expr) => {
        $crate::__profile_scope!($name);
    };
}

/// Adds `amount` (a `u64`) to the per-frame counter `name`, e.g. draw calls issued.
///
/// Counters restart from zero at every frame collection. Several call sites may add to the same name: their
/// amounts are summed.
///
/// ```
/// fresnel_core::profile_count!("render.draw_calls", 1);
/// ```
#[macro_export]
macro_rules! profile_count {
    ($name:expr, $amount:expr) => {
        $crate::__profile_counter!(add, $name, $amount)
    };
}

/// Sets the per-frame counter `name` to `value` (a `u64`), e.g. the number of live entities.
///
/// Counters restart from zero at every frame collection, so a value is set again every frame. A name should be
/// set from a single call site: values set from several call sites are summed.
///
/// ```
/// let entities = vec![(); 1_200];
/// fresnel_core::profile_set!("ecs.entities", entities.len() as u64);
/// ```
#[macro_export]
macro_rules! profile_set {
    ($name:expr, $value:expr) => {
        $crate::__profile_counter!(set, $name, $value)
    };
}

/// Implementation of [`profile_scope!`]: a guard that lives until the end of the caller's block.
#[cfg(feature = "profiling")]
#[doc(hidden)]
#[macro_export]
macro_rules! __profile_scope {
    ($name:expr) => {
        let _profile_zone = $crate::profile::__private::ZoneGuard::begin($name);
    };
}

/// Implementation of [`profile_count!`] and [`profile_set!`]: one static counter per call site.
#[cfg(feature = "profiling")]
#[doc(hidden)]
#[macro_export]
macro_rules! __profile_counter {
    ($operation:ident, $name:expr, $value:expr) => {{
        static COUNTER: $crate::profile::__private::Counter =
            $crate::profile::__private::Counter::new($name);
        COUNTER.$operation($value);
    }};
}

/// Disabled [`profile_scope!`]: type-checks the name, generates no code.
#[cfg(not(feature = "profiling"))]
#[doc(hidden)]
#[macro_export]
macro_rules! __profile_scope {
    ($name:expr) => {
        let _: &'static str = $name;
    };
}

/// Disabled [`profile_count!`] and [`profile_set!`]: type-checks the arguments inside a closure that is never
/// called, so they are not evaluated and the variables they use do not trigger unused warnings.
#[cfg(not(feature = "profiling"))]
#[doc(hidden)]
#[macro_export]
macro_rules! __profile_counter {
    ($operation:ident, $name:expr, $value:expr) => {{
        let _: &'static str = $name;
        let _ = || -> u64 { $value };
    }};
}
