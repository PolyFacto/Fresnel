//! The color each frame starts from.

use fresnel_ecs::Resource;

use crate::color::Color;

/// The color shown where no sprite was drawn, a resource the presentation may change. Lights and the
/// [`Exposure`](crate::Exposure) do not change it; like the rest of the image, it goes through the
/// [`Tonemapping`](crate::Tonemapping): black stays black.
///
/// Without the resource in the world, it is black.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ClearColor(pub Color);

impl Resource for ClearColor {}
