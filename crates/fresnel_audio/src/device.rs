//! The device thread: drives the output device and decodes the streamed sounds ahead of their voices.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::Error;
use crate::mixer::Mixer;
use crate::output::Output;
use crate::shared::Shared;
use crate::streaming::Streamer;

/// The device thread's wait between two rounds: streams are refilled, and the silent output mixes, this often.
const ROUND_INTERVAL: Duration = Duration::from_millis(10);
/// The device thread's name, in the profiler and debuggers.
const THREAD_NAME: &str = "fresnel audio device";

/// The thread that drives the device, stopped when dropped.
pub(crate) struct DeviceThread {
    thread: Option<JoinHandle<()>>,
    is_stopping: Arc<AtomicBool>,
}

impl DeviceThread {
    /// Starts the thread, which plays `mixer` and refills the streams of `streamer`.
    pub(crate) fn spawn(
        mixer: Mixer,
        shared: Arc<Shared>,
        streamer: Streamer,
    ) -> Result<Self, Error> {
        let is_stopping = Arc::new(AtomicBool::new(false));
        let stopping = Arc::clone(&is_stopping);
        let thread = thread::Builder::new()
            .name(THREAD_NAME.to_owned())
            .spawn(move || run(mixer, shared, streamer, &stopping))
            .map_err(Error::Thread)?;
        Ok(Self {
            thread: Some(thread),
            is_stopping,
        })
    }

    /// Wakes the thread before its next round: a new stream waits to be decoded.
    pub(crate) fn wake(&self) {
        if let Some(thread) = &self.thread {
            thread.thread().unpark();
        }
    }
}

impl Drop for DeviceThread {
    fn drop(&mut self) {
        self.is_stopping.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            if thread.join().is_err() {
                fresnel_core::error!("the audio device thread panicked");
            }
        }
    }
}

/// The thread's loop, until `is_stopping`.
fn run(mixer: Mixer, shared: Arc<Shared>, mut streamer: Streamer, is_stopping: &AtomicBool) {
    let mut output = Output::new(Arc::new(Mutex::new(mixer)), shared, Instant::now());
    while !is_stopping.load(Ordering::Acquire) {
        output.maintain(Instant::now());
        streamer.refill();
        thread::park_timeout(ROUND_INTERVAL);
    }
}
