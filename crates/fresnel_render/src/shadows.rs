//! Shadows found in screen space: each pixel looks towards each light through the depth of what the camera sees,
//! and is in shadow when something stands in front of the way.

use fresnel_ecs::Resource;

/// How sprites cast shadows, a resource of the game: the directional light's and those of the
/// [`PointLight`](crate::PointLight)s that [cast shadows](crate::PointLight::casts_shadows).
///
/// Sprites exist only as seen from the camera: each pixel looks towards the light through the depth of what the
/// frame shows, and is in shadow when something stands in front of the way, between its front and its back. Packed
/// sprites know where their back is (their back depth layer); for plain sprites it is taken to be
/// [`thickness_m`](Self::thickness_m) behind their front. What the camera does not see casts nothing: something
/// out of the screen, or hidden behind something else. Without the resource, [`Shadows::default`].
///
/// ```
/// use fresnel_ecs::World;
/// use fresnel_render::Shadows;
///
/// let mut world = World::new();
/// // A sunset: longer shadows.
/// world.insert_resource(Shadows {
///     sun_reach_m: 10.0,
///     ..Shadows::default()
/// });
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadows {
    /// Whether lights cast shadows at all.
    pub is_enabled: bool,
    /// Meters behind the front of what the camera sees that it is taken to fill, where its back is unknown (plain
    /// sprites): what a way passing further behind it misses. Too thin, light leaks behind thick props; too thick, thin ones (a post, a
    /// leg) cast shadows as long as walls behind them.
    pub thickness_m: f32,
    /// Meters a pixel looks towards the directional light: the longest shadow it casts. A caster of height `h`
    /// under a light at elevation `e` needs `h / sin(e)`.
    pub sun_reach_m: f32,
    /// Depths read along each way towards a light, at least 1: more finds thinner casters, and costs more.
    pub steps: u32,
}

impl Shadows {
    /// Default [`thickness_m`](Self::thickness_m): about a pillar's or a character's depth.
    pub const DEFAULT_THICKNESS_M: f32 = 0.5;
    /// Default [`sun_reach_m`](Self::sun_reach_m): a 3 m pillar's whole shadow under a sun 30° high.
    pub const DEFAULT_SUN_REACH_M: f32 = 6.0;
    /// Default [`steps`](Self::steps).
    pub const DEFAULT_STEPS: u32 = 24;
}

impl Default for Shadows {
    /// Enabled, [`DEFAULT_THICKNESS_M`](Self::DEFAULT_THICKNESS_M) where the sprites do not say,
    /// [`DEFAULT_SUN_REACH_M`](Self::DEFAULT_SUN_REACH_M), [`DEFAULT_STEPS`](Self::DEFAULT_STEPS).
    fn default() -> Self {
        Self {
            is_enabled: true,
            thickness_m: Self::DEFAULT_THICKNESS_M,
            sun_reach_m: Self::DEFAULT_SUN_REACH_M,
            steps: Self::DEFAULT_STEPS,
        }
    }
}

impl Resource for Shadows {}
