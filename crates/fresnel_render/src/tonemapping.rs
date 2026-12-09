//! How the lit image, brighter than any screen, becomes what the screen shows.

use fresnel_ecs::Resource;

/// The curve bringing the exposed light to the screen, a resource the presentation may change (ADR 0045):
/// light far above white rolls off toward it instead of clipping, so that fires and the sun keep their shapes.
///
/// Without the resource, [`Tonemapping::AgX`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tonemapping {
    /// AgX, the view transform Blender shows by default since 4.0: what the artist sees while modeling. Bright
    /// colors turn paler toward white while keeping their hue: a fire goes from orange to white, not yellow.
    #[default]
    AgX,
    /// ACES filmic: more contrast and saturation; very bright colors drift toward yellow, cyan and magenta on
    /// their way to white.
    AcesFilmic,
}

impl Resource for Tonemapping {}

impl Tonemapping {
    /// Every tonemapper, as the shader numbers them (`TONEMAP_*` in `shaders/tonemapping.wgsl`).
    const ALL: [Self; 2] = [Self::AgX, Self::AcesFilmic];

    /// The tonemapper's number, as the shader reads it.
    pub(crate) fn code(self) -> u32 {
        Self::ALL
            .iter()
            .position(|tonemapping| *tonemapping == self)
            .expect("every tonemapper is listed") as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_match_the_shader() {
        let shader = include_str!("shaders/tonemapping.wgsl");
        assert_eq!(Tonemapping::AgX.code(), 0);
        assert_eq!(Tonemapping::AcesFilmic.code(), 1);
        assert!(shader.contains("const TONEMAP_AGX: u32 = 0u;"));
        assert!(shader.contains("const TONEMAP_ACES_FILMIC: u32 = 1u;"));
    }
}
