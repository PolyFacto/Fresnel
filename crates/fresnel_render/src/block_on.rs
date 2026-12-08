//! Waiting for a future on the calling thread (ADR 0022): wgpu hands out the adapter and the device as futures,
//! which the engine waits for once, at startup, without an async runtime.

use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

/// Wakes the thread waiting in [`block_on`].
struct ThreadWaker(Thread);

impl Wake for ThreadWaker {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.0.unpark();
    }
}

/// Runs `future` to completion on the calling thread, and returns its output.
///
/// Between two polls the thread is parked until the future's waker is called: a future that is not ready
/// costs no CPU while it waits. A spurious unpark only costs an extra poll.
pub(crate) fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    let waker = Waker::from(Arc::new(ThreadWaker(thread::current())));
    let mut context = Context::from_waker(&waker);
    loop {
        if let Poll::Ready(output) = future.as_mut().poll(&mut context) {
            return output;
        }
        thread::park();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    /// A future ready on its first poll.
    #[test]
    fn ready_future_gives_its_output() {
        assert_eq!(block_on(async { 42 }), 42);
    }

    /// A future that is pending a given number of times, waking its waker before returning each time.
    struct PendingTimes(u32);

    impl Future for PendingTimes {
        type Output = &'static str;

        fn poll(
            mut self: std::pin::Pin<&mut Self>,
            context: &mut Context<'_>,
        ) -> Poll<Self::Output> {
            if self.0 == 0 {
                return Poll::Ready("done");
            }
            self.0 -= 1;
            context.waker().wake_by_ref();
            Poll::Pending
        }
    }

    #[test]
    fn future_woken_during_its_poll_completes() {
        assert_eq!(block_on(PendingTimes(3)), "done");
    }

    /// A future completed by another thread, which wakes the waiting one: what a GPU driver callback does.
    struct Completion {
        value: Mutex<Option<u32>>,
        waker: Mutex<Option<Waker>>,
    }

    impl Future for &Completion {
        type Output = u32;

        fn poll(self: std::pin::Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
            let value = *self.value.lock().expect("no test thread panics");
            match value {
                Some(value) => Poll::Ready(value),
                None => {
                    *self.waker.lock().expect("no test thread panics") =
                        Some(context.waker().clone());
                    Poll::Pending
                }
            }
        }
    }

    #[test]
    fn future_completed_by_another_thread_wakes_the_waiting_one() {
        let completion = Completion {
            value: Mutex::new(None),
            waker: Mutex::new(None),
        };
        thread::scope(|scope| {
            scope.spawn(|| {
                // Complete only once the waiting thread has polled, and so registered its waker.
                let waker = loop {
                    if let Some(waker) = completion
                        .waker
                        .lock()
                        .expect("no test thread panics")
                        .take()
                    {
                        break waker;
                    }
                    thread::yield_now();
                };
                *completion.value.lock().expect("no test thread panics") = Some(7);
                waker.wake();
            });
            assert_eq!(block_on(&completion), 7);
        });
    }
}
