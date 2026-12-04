//! The `unsafe` code of the job system: type-erased jobs, which may borrow the data of their
//! scope, the scopes that wait for them, and the lock-free queues that carry them between threads.
//!
//! Everything this module exposes is safe to use: the contracts of its `unsafe` code are upheld
//! inside it.

mod deque;
mod injector;
mod job;
mod scope;

pub(crate) use deque::{Deque, Steal, Stealer};
pub(crate) use injector::Injector;
pub(crate) use job::JobRef;
pub use scope::Scope;
pub(crate) use scope::run_scope;
