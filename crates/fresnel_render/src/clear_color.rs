//! The color each frame starts from.

use fresnel_ecs::Resource;

use crate::color::Color;

/// The color shown where no sprite was drawn, a resource the presentation may change. It shows as it is: lights
/// and the [`Exposure`](crate::Exposure) do not change it.
///
/// Without the resource in the world, it is black.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ClearColor(pub Color);

impl Resource for ClearColor {}
