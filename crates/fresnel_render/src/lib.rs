//! Rendering layer of the Fresnel engine, on top of wgpu (ADR 0002): the rest of the engine and the games never
//! see wgpu.
//!
//! A [`Renderer`] chooses the GPU (a discrete one first, Vulkan before DX12: ADR 0024), opens it, and draws each
//! frame into the window's surface: for now, it clears it to the [`ClearColor`] resource. It follows the window's
//! size, presents with VSync on or off, and recovers on its own when the surface goes out of date or is lost; a
//! lost GPU is reported as [`Error::DeviceLost`].
//!
//! The windowed runner of `fresnel_platform` owns the renderer: it creates it with the window and calls it after
//! the presentation of each visible frame. Games describe what to draw through resources.
//!
//! # Features
//!
//! - `profiling`: records zones for acquiring the frame's image (`render.acquire`, which includes waiting for
//!   the display with VSync on), recording and submitting the GPU work (`render.submit`) and presenting
//!   (`render.present`), and counts frames skipped for want of an image (`render.skipped_frames`), through
//!   `fresnel_core`'s profiling.
//!
//! Design notes: `docs/architecture/rendering.md`.

#![forbid(unsafe_code)]

mod adapter;
mod block_on;
mod clear_color;
mod error;
mod gpu;
mod present;
mod renderer;
mod surface;

pub use clear_color::ClearColor;
pub use error::Error;
pub use renderer::Renderer;
