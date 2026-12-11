//! The engine's API as scripts see it: the world's entities and components, events, input, the clock, and
//! deterministic math (ADR 0060).

mod components;
mod context;
mod convert;
mod globals;
mod libraries;
mod math;

pub(crate) use components::RegisteredGlobals;
pub(crate) use context::{LentWorld, RunContext, is_alive};
pub(crate) use convert::to_lua;
pub(crate) use globals::set_globals;
pub(crate) use math::{DISABLED_BUILTINS, replace_transcendental_functions};
