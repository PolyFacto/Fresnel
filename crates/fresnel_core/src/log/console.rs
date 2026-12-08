//! Color support detection for the console output.

use std::io::{self, IsTerminal};

use super::format::Style;

/// Environment variable that disables colors when set to a non-empty value (<https://no-color.org>).
const NO_COLOR_ENV_VAR: &str = "NO_COLOR";

/// Style of the console output: colored only when stderr is a terminal that understands ANSI escapes and the
/// user did not opt out through `NO_COLOR`.
pub(crate) fn console_style() -> Style {
    let is_opted_out = std::env::var_os(NO_COLOR_ENV_VAR).is_some_and(|value| !value.is_empty());
    if !is_opted_out && io::stderr().is_terminal() && enable_ansi_escapes() {
        Style::Colored
    } else {
        Style::Plain
    }
}

/// Terminals on Linux understand ANSI escapes natively.
#[cfg(not(windows))]
const fn enable_ansi_escapes() -> bool {
    true
}

#[cfg(windows)]
use windows::enable_ansi_escapes;

/// Windows consoles only interpret ANSI escapes once virtual terminal processing is enabled on them.
#[cfg(windows)]
#[allow(
    unsafe_code,
    reason = "calls two kernel32 console functions; no allowlisted crate exposes them"
)]
mod windows {
    use std::ffi::c_void;
    use std::io;
    use std::os::windows::io::AsRawHandle;

    /// `BOOL` of the Win32 API: zero means failure.
    type Bool = i32;
    /// Win32 `HANDLE`.
    type Handle = *mut c_void;

    /// Console mode flag making the console interpret ANSI escape sequences.
    const ENABLE_VIRTUAL_TERMINAL_PROCESSING: u32 = 0x0004;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetConsoleMode(console: Handle, mode: *mut u32) -> Bool;
        fn SetConsoleMode(console: Handle, mode: u32) -> Bool;
    }

    /// Enables ANSI escapes on the console attached to stderr; returns whether they are supported.
    pub(super) fn enable_ansi_escapes() -> bool {
        let console = io::stderr().as_raw_handle();
        let mut mode = 0;
        // SAFETY: `console` is the process's stderr handle (an invalid or non-console handle only makes the
        // call fail), and `mode` is a valid, writable `u32` for the duration of the call.
        if unsafe { GetConsoleMode(console, &raw mut mode) } == 0 {
            return false;
        }
        if mode & ENABLE_VIRTUAL_TERMINAL_PROCESSING != 0 {
            return true;
        }
        // SAFETY: `console` was just accepted by `GetConsoleMode` as a console handle; the call takes the mode
        // by value.
        unsafe { SetConsoleMode(console, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING) != 0 }
    }
}
