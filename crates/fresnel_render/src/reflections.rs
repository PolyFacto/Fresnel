//! PROTOTYPE (issue #192): the settings of the screen-space reflections tried before their ADR. Not for `main`.

use fresnel_ecs::Resource;

/// How the prototype finds the reflections of rough surfaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReflectionMode {
    /// No reflection but the ambient light's.
    Off,
    /// One mirror ray a pixel, blurred over a disk as wide as the roughness and the distance to what it hit say.
    MirrorBlur,
    /// One ray a pixel drawn from the roughness' lobe each frame, averaged over neighbors and frames.
    Stochastic,
}

impl ReflectionMode {
    /// The next mode, around.
    #[must_use]
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::MirrorBlur,
            Self::MirrorBlur => Self::Stochastic,
            Self::Stochastic => Self::Off,
        }
    }
}

/// The prototype's settings, a resource; the renderer's defaults when the world lacks it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reflections {
    pub mode: ReflectionMode,
    /// Rays at half the screen's resolution.
    pub is_half_resolution: bool,
    /// Depths read along a ray.
    pub steps: u32,
    /// Meters a ray goes.
    pub reach_m: f32,
    /// Roughness from which a surface reflects the ambient light alone; reflections fade from `fade_roughness`.
    pub max_roughness: f32,
    pub fade_roughness: f32,
    /// The share of the frame in the reflections' history: 1 keeps no history.
    pub current_share: f32,
    /// Meters behind its front a surface of unknown thickness is taken as filled.
    pub thickness_m: f32,
    /// The roughness given to the floor (surfaces facing up at Z = 0), to try a polished floor without new art.
    pub floor_roughness: Option<f32>,
    /// The least metallic of that floor: 1 makes it polished metal, whose reflections show at full strength.
    pub floor_metallic: f32,
    /// Reflects the environment map (`FRESNEL_PROTO_ENVIRONMENT`) where the screen has nothing, if there is one.
    pub uses_environment: bool,
}

impl Default for Reflections {
    fn default() -> Self {
        Self {
            mode: ReflectionMode::Off,
            is_half_resolution: false,
            steps: 32,
            reach_m: 12.0,
            max_roughness: 0.6,
            fade_roughness: 0.4,
            current_share: 1.0,
            thickness_m: 0.3,
            floor_roughness: None,
            floor_metallic: 0.0,
            uses_environment: true,
        }
    }
}

impl Resource for Reflections {}
