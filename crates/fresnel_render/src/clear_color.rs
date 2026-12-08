//! The color each frame starts from.

use fresnel_ecs::Resource;

use crate::color::Color;

/// The color the window is cleared to at the start of each frame, a resource the presentation may change.
///
/// Without the resource in the world, frames are cleared to black.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ClearColor(pub Color);

impl Resource for ClearColor {}
