//! The time limit of script calls: a watchdog thread stops a call that runs too long, such as an endless loop.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use mlua::{InterruptHandle, Lua, VmState};

use crate::Error;
use crate::failure::location;

/// How long one call into a script may run before it is stopped: an endless loop then costs the game a hitch of
/// this length, never a freeze. A correct script runs for microseconds per tick, far below it.
pub(crate) const CALL_TIME_LIMIT: Duration = Duration::from_millis(250);
/// How often the watchdog checks the running call: a call is stopped between [`CALL_TIME_LIMIT`] and this much
/// later.
const CHECK_INTERVAL: Duration = Duration::from_millis(50);
/// Name of the watchdog's thread, shown in logs and profilers.
const THREAD_NAME: &str = "script-watchdog";

/// Stops calls into the scripts of one virtual machine that run longer than [`CALL_TIME_LIMIT`].
///
/// A thread of its own wakes every [`CHECK_INTERVAL`]; if a call has run past the limit, it asks the virtual
/// machine to interrupt the script at its next loop iteration or function call, which raises an error at that line.
/// Scripts pay nothing for it while they run: the virtual machine only checks for an interrupt once one is asked
/// for. The point at which a call is stopped depends on the machine's speed; only a script already broken reaches
/// it, so a correct script stays deterministic.
#[derive(Debug)]
pub(crate) struct Watchdog {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

/// What the watchdog's thread and the virtual machine's interrupt share with the simulation.
#[derive(Debug)]
struct Shared {
    clock: CallClock,
    is_stopping: AtomicBool,
    /// Set once the interrupt is installed, which needs its callback, which needs this.
    interrupt: OnceLock<InterruptHandle>,
}

impl Watchdog {
    /// Watches the calls into `lua`, which it installs its interrupt in.
    ///
    /// # Errors
    ///
    /// [`Error::Watchdog`] if the system cannot start the watchdog's thread.
    pub(crate) fn new(lua: &Lua) -> Result<Self, Error> {
        let shared = Arc::new(Shared {
            clock: CallClock::new(),
            is_stopping: AtomicBool::new(false),
            interrupt: OnceLock::new(),
        });
        let handle = lua.set_interrupt_oneshot({
            let shared = Arc::clone(&shared);
            move |lua| stop_if_overdue(lua, &shared)
        });
        shared
            .interrupt
            .set(handle)
            .expect("the interrupt handle is set once, here");
        let thread = thread::Builder::new()
            .name(THREAD_NAME.to_owned())
            .spawn({
                let shared = Arc::clone(&shared);
                move || watch(&shared)
            })
            .map_err(Error::Watchdog)?;
        Ok(Self {
            shared,
            thread: Some(thread),
        })
    }

    /// Times a call into the scripts until the returned guard is dropped.
    pub(crate) fn time_call(&self) -> CallGuard<'_> {
        self.shared.clock.start();
        CallGuard {
            clock: &self.shared.clock,
        }
    }
}

impl Drop for Watchdog {
    fn drop(&mut self) {
        self.shared.is_stopping.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            // Fails only if the thread panicked, which its loop never does: nothing is left to clean up.
            let _ = thread.join();
        }
    }
}

/// A call into the scripts, timed until dropped.
pub(crate) struct CallGuard<'a> {
    clock: &'a CallClock,
}

impl Drop for CallGuard<'_> {
    fn drop(&mut self) {
        self.clock.end();
    }
}

/// The watchdog's thread: checks the running call every [`CHECK_INTERVAL`] until the watchdog is dropped.
fn watch(shared: &Shared) {
    while !shared.is_stopping.load(Ordering::Acquire) {
        thread::park_timeout(CHECK_INTERVAL);
        if shared.clock.is_overdue()
            && let Some(interrupt) = shared.interrupt.get()
        {
            interrupt.arm();
        }
    }
}

/// The interrupt the watchdog asks for: raises an error in the running script if its call is still overdue, and
/// asks again, so that a script catching the error with `pcall` is stopped at its next loop iteration.
fn stop_if_overdue(lua: &Lua, shared: &Shared) -> mlua::Result<VmState> {
    // The call that ran too long may have returned since the watchdog asked: the interrupt then reaches a later call.
    if !shared.clock.is_overdue() {
        return Ok(VmState::Continue);
    }
    if let Some(interrupt) = shared.interrupt.get() {
        interrupt.arm();
    }
    Err(mlua::Error::runtime(format!(
        "{}: stopped after running longer than {} ms",
        location(lua),
        CALL_TIME_LIMIT.as_millis()
    )))
}

/// When the running call into the scripts started, shared between the simulation and the watchdog.
#[derive(Debug)]
struct CallClock {
    epoch: Instant,
    /// Nanoseconds from `epoch` to the start of the running call, plus one; zero while no call runs.
    started: AtomicU64,
}

impl CallClock {
    fn new() -> Self {
        Self {
            epoch: Instant::now(),
            started: AtomicU64::new(0),
        }
    }

    fn start(&self) {
        self.started.store(self.now() + 1, Ordering::Release);
    }

    fn end(&self) {
        self.started.store(0, Ordering::Release);
    }

    /// Whether a call is running and started more than [`CALL_TIME_LIMIT`] ago.
    fn is_overdue(&self) -> bool {
        match self.started.load(Ordering::Acquire) {
            0 => false,
            started => {
                let limit = u64::try_from(CALL_TIME_LIMIT.as_nanos()).unwrap_or(u64::MAX);
                self.now().saturating_sub(started - 1) > limit
            }
        }
    }

    /// Nanoseconds since `epoch`.
    fn now(&self) -> u64 {
        u64::try_from(self.epoch.elapsed().as_nanos()).unwrap_or(u64::MAX)
    }
}
