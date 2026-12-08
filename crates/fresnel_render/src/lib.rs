//! Rendering layer of the Fresnel engine, on top of wgpu (ADR 0002): the rest of the engine and the games never
//! see wgpu.
//!
//! A [`Renderer`] chooses the GPU (a discrete one first, Vulkan before DX12: ADR 0024), opens it, and draws each
//! frame into the window's surface: for now, it clears it to the [`ClearColor`] resource, then draws the
//! [`DebugLines`] resource through the [`Camera`] resource. It follows the window's size, presents with VSync on
//! or off, and recovers on its own when the surface goes out of date or is lost; a lost GPU is reported as
//! [`Error::DeviceLost`].
//!
//! The windowed runner of `fresnel_platform` owns the renderer: it creates it with the window and calls it after
//! the presentation of each visible frame. Games describe what to draw through resources.
//!
//! The [`Camera`] is orthographic, at the project's [`CameraAngle`]. Its [`CameraView`] converts between the
//! window's pixels and the world, for instance to find the point of the ground under the cursor:
//!
//! ```
//! use fresnel_core::math::{UVec2, Vec2};
//! use fresnel_render::{Camera, CameraAngle};
//!
//! let camera = Camera {
//!     angle: CameraAngle::ISOMETRIC,
//!     ..Camera::default()
//! };
//! let view = camera.view(UVec2::new(1920, 1080));
//! let aimed = view.ground_point(Vec2::new(1200.0, 400.0));
//! assert!(aimed.is_some());
//! ```
//!
//! # Features
//!
//! - `profiling`: records zones for acquiring the frame's image (`render.acquire`, which includes waiting for
//!   the display with VSync on), recording and submitting the GPU work (`render.submit`) and presenting
//!   (`render.present`), counts frames skipped for want of an image (`render.skipped_frames`) and sets the
//!   debug line segments drawn (`render.debug_lines`), through `fresnel_core`'s profiling.
//!
//! Design notes: `docs/architecture/rendering.md`.

#![forbid(unsafe_code)]

mod adapter;
mod block_on;
mod camera;
mod clear_color;
mod color;
mod debug_lines;
mod error;
mod gpu;
mod line_pass;
mod present;
mod renderer;
mod surface;
mod view_uniform;

pub use camera::{Camera, CameraAngle, CameraView};
pub use clear_color::ClearColor;
pub use color::Color;
pub use debug_lines::DebugLines;
pub use error::Error;
pub use renderer::Renderer;
