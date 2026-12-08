//! Logging macros, exported at the crate root.

/// Logs a message at the given [`Level`](crate::log::Level), with `format!` syntax.
///
/// The arguments are only evaluated and formatted if the record passes the filters.
///
/// ```
/// use fresnel_core::log::Level;
///
/// let level = Level::Warn;
/// fresnel_core::log!(level, "{} sprites dropped", 3);
/// ```
#[macro_export]
macro_rules! log {
    ($level:expr, $($arg:tt)+) => {{
        let level: $crate::log::Level = $level;
        if $crate::log::__private::is_enabled(level) {
            $crate::log::__private::dispatch(level, ::core::module_path!(), ::core::format_args!($($arg)+));
        }
    }};
}

/// Logs a message at [`Level::Error`](crate::log::Level::Error): something failed.
///
/// ```
/// fresnel_core::error!("cannot load `{}`", "hero.ron");
/// ```
#[macro_export]
macro_rules! error {
    ($($arg:tt)+) => { $crate::log!($crate::log::Level::Error, $($arg)+) };
}

/// Logs a message at [`Level::Warn`](crate::log::Level::Warn): degraded but still working.
///
/// ```
/// fresnel_core::warn!("falling back to the default atlas");
/// ```
#[macro_export]
macro_rules! warn {
    ($($arg:tt)+) => { $crate::log!($crate::log::Level::Warn, $($arg)+) };
}

/// Logs a message at [`Level::Info`](crate::log::Level::Info): lifecycle events.
///
/// ```
/// fresnel_core::info!("scene `{}` loaded", "forest");
/// ```
#[macro_export]
macro_rules! info {
    ($($arg:tt)+) => { $crate::log!($crate::log::Level::Info, $($arg)+) };
}

/// Logs a message at [`Level::Debug`](crate::log::Level::Debug). Compiled out of release builds.
///
/// ```
/// let entity_count = 1_200;
/// fresnel_core::debug!("{entity_count} entities spawned");
/// ```
#[macro_export]
macro_rules! debug {
    ($($arg:tt)+) => { $crate::log!($crate::log::Level::Debug, $($arg)+) };
}

/// Logs a message at [`Level::Trace`](crate::log::Level::Trace). Compiled out of release builds.
///
/// ```
/// fresnel_core::trace!("visiting archetype {}", 4);
/// ```
#[macro_export]
macro_rules! trace {
    ($($arg:tt)+) => { $crate::log!($crate::log::Level::Trace, $($arg)+) };
}

/// Logs a message at most once per interval at this call site, for messages that may repeat every frame.
///
/// Messages held back are counted; the next emitted one ends with
/// `(N similar messages suppressed)`.
///
/// ```
/// use std::time::Duration;
/// use fresnel_core::log::Level;
///
/// /// Interval between two reports of a missing sprite.
/// const MISSING_SPRITE_REPORT_INTERVAL: Duration = Duration::from_secs(1);
///
/// for frame in 0..1_000 {
///     fresnel_core::log_every!(MISSING_SPRITE_REPORT_INTERVAL, Level::Warn, "sprite missing at frame {frame}");
/// }
/// ```
#[macro_export]
macro_rules! log_every {
    ($interval:expr, $level:expr, $($arg:tt)+) => {{
        static LIMITER: $crate::log::__private::RateLimiter = $crate::log::__private::RateLimiter::new();
        let level: $crate::log::Level = $level;
        if $crate::log::__private::is_enabled(level)
            && let ::core::option::Option::Some(suppressed) = LIMITER.check($interval)
        {
            $crate::log::__private::dispatch(
                level,
                ::core::module_path!(),
                ::core::format_args!(
                    "{}{}",
                    ::core::format_args!($($arg)+),
                    $crate::log::__private::SuppressedSuffix(suppressed),
                ),
            );
        }
    }};
}
