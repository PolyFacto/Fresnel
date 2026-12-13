//! What scripts see of the rendering (ADR 0060): colors, lights, the look of sprites, and the post-processing and fog
//! volumes carry.

use fresnel_core::math::Vec3;
use fresnel_ecs::World;
use fresnel_script::{
    ComponentDescription, ScriptComponent, ScriptType, ScriptValue, register_component,
};

use crate::{
    AnimatedSprite, AreaLight, Color, Fog, PointLight, PostProcess, ShowsThrough, SpotLight, Sprite,
};

/// A light a script spawns before giving it its fields: white, and dark until given its intensity.
const SCRIPTED_LIGHT: PointLight = PointLight::new(Color::WHITE, 0.0, SCRIPTED_LIGHT_RANGE_M);
/// A spot light a script spawns before giving it its fields: as [`SCRIPTED_LIGHT`], in Blender's default cone,
/// shining straight down.
const SCRIPTED_SPOT: SpotLight = SpotLight::new(Color::WHITE, 0.0, SCRIPTED_LIGHT_RANGE_M);
/// An area light a script spawns before giving it its fields: as [`SCRIPTED_LIGHT`], a square meter shining
/// straight down.
const SCRIPTED_AREA: AreaLight = AreaLight::new(
    Color::WHITE,
    0.0,
    SCRIPTED_LIGHT_RANGE_M,
    SCRIPTED_AREA_SIDE_M,
    SCRIPTED_AREA_SIDE_M,
);
/// The sides of an area light a script spawns, until it gives others, in meters: a ceiling panel's.
const SCRIPTED_AREA_SIDE_M: f32 = 1.0;
/// The range of a light a script spawns, until it gives another, in meters: a lamp's.
const SCRIPTED_LIGHT_RANGE_M: f32 = 5.0;

/// Makes the rendering's components known to scripts: [`PointLight`], [`SpotLight`], [`AreaLight`], [`Sprite`],
/// [`AnimatedSprite`], [`ShowsThrough`], [`PostProcess`] and [`Fog`].
pub(crate) fn register_script_components(world: &mut World) {
    register_component::<PointLight>(world);
    register_component::<SpotLight>(world);
    register_component::<AreaLight>(world);
    register_component::<Sprite>(world);
    register_component::<AnimatedSprite>(world);
    register_component::<ShowsThrough>(world);
    register_component::<PostProcess>(world);
    register_component::<Fog>(world);
}

/// A color is a `vector` to scripts: red, green and blue, linear.
impl ScriptType for Color {
    const LUAU_TYPE: &'static str = "vector";

    fn to_script(&self) -> ScriptValue {
        ScriptValue::Vector(Vec3::new(self.red, self.green, self.blue))
    }

    fn from_script(value: &ScriptValue, world: &World) -> Option<Self> {
        Vec3::from_script(value, world).map(|color| Self::new(color.x, color.y, color.z))
    }
}

/// `PointLight[torch].intensity_lm = 800`; `world.spawn({ Position = p, PointLight = { intensity_lm = 800 } })`
/// lights a new one, white and reaching 5 m unless given its `color` and `range_m`.
impl ScriptComponent for PointLight {
    const NAME: &'static str = "PointLight";

    fn describe(description: &mut ComponentDescription<Self>) {
        description
            .field(
                "color",
                |light| light.color,
                |light, color| light.color = color,
            )
            .field(
                "intensity_lm",
                |light| light.intensity_lm,
                |light, intensity| light.intensity_lm = intensity,
            )
            .field(
                "range_m",
                |light| light.range_m,
                |light, range| light.range_m = range,
            )
            .field(
                "casts_shadows",
                |light| light.casts_shadows,
                |light, casts_shadows| light.casts_shadows = casts_shadows,
            )
            .constructed_by(|| SCRIPTED_LIGHT);
    }
}

/// `SpotLight[lamp].cone_angle = math.rad(60)`; `world.spawn({ Position = p, SpotLight = { intensity_lm = 800 } })`
/// lights a new one, white, reaching 5 m, in Blender's default cone (45°, blended over 0.15), shining straight down,
/// unless given its other fields. Angles in radians, as `AnimatedSprite.heading`.
impl ScriptComponent for SpotLight {
    const NAME: &'static str = "SpotLight";

    fn describe(description: &mut ComponentDescription<Self>) {
        description
            .field(
                "color",
                |light| light.color,
                |light, color| light.color = color,
            )
            .field(
                "intensity_lm",
                |light| light.intensity_lm,
                |light, intensity| light.intensity_lm = intensity,
            )
            .field(
                "range_m",
                |light| light.range_m,
                |light, range| light.range_m = range,
            )
            .field(
                "cone_angle",
                |light| light.cone_angle,
                |light, angle| light.cone_angle = angle,
            )
            .field(
                "cone_blend",
                |light| light.cone_blend,
                |light, blend| light.cone_blend = blend,
            )
            .field(
                "aim_heading",
                |light| light.aim_heading,
                |light, heading| light.aim_heading = heading,
            )
            .field(
                "aim_elevation",
                |light| light.aim_elevation,
                |light, elevation| light.aim_elevation = elevation,
            )
            .field(
                "casts_shadows",
                |light| light.casts_shadows,
                |light, casts_shadows| light.casts_shadows = casts_shadows,
            )
            .constructed_by(|| SCRIPTED_SPOT);
    }
}

/// `AreaLight[window].width_m = 2`; `world.spawn({ Position = p, AreaLight = { intensity_lm = 2000 } })` lights a
/// new one, white, reaching 5 m, of 1 × 1 m, shining straight down, unless given its other fields. Angles in
/// radians, as `AnimatedSprite.heading`.
impl ScriptComponent for AreaLight {
    const NAME: &'static str = "AreaLight";

    fn describe(description: &mut ComponentDescription<Self>) {
        description
            .field(
                "color",
                |light| light.color,
                |light, color| light.color = color,
            )
            .field(
                "intensity_lm",
                |light| light.intensity_lm,
                |light, intensity| light.intensity_lm = intensity,
            )
            .field(
                "range_m",
                |light| light.range_m,
                |light, range| light.range_m = range,
            )
            .field(
                "width_m",
                |light| light.width_m,
                |light, width| light.width_m = width,
            )
            .field(
                "height_m",
                |light| light.height_m,
                |light, height| light.height_m = height,
            )
            .field(
                "aim_heading",
                |light| light.aim_heading,
                |light, heading| light.aim_heading = heading,
            )
            .field(
                "aim_elevation",
                |light| light.aim_elevation,
                |light, elevation| light.aim_elevation = elevation,
            )
            .field(
                "casts_shadows",
                |light| light.casts_shadows,
                |light, casts_shadows| light.casts_shadows = casts_shadows,
            )
            .constructed_by(|| SCRIPTED_AREA);
    }
}

/// `Sprite[marker].tint` and `.emission_nits`: its image is the scene's.
impl ScriptComponent for Sprite {
    const NAME: &'static str = "Sprite";

    fn describe(description: &mut ComponentDescription<Self>) {
        description
            .field(
                "tint",
                |sprite| sprite.tint,
                |sprite, tint| sprite.tint = tint,
            )
            .field(
                "emission_nits",
                |sprite| sprite.emission_nits,
                |sprite, nits| sprite.emission_nits = nits,
            );
    }
}

/// `AnimatedSprite[orb].heading` (radians), `.tint` and `.emission_nits`: its sprite and animation are the scene's.
impl ScriptComponent for AnimatedSprite {
    const NAME: &'static str = "AnimatedSprite";

    fn describe(description: &mut ComponentDescription<Self>) {
        description
            .field(
                "heading",
                |sprite| sprite.heading,
                |sprite, heading| sprite.heading = heading,
            )
            .field(
                "tint",
                |sprite| sprite.tint,
                |sprite, tint| sprite.tint = tint,
            )
            .field(
                "emission_nits",
                |sprite| sprite.emission_nits,
                |sprite, nits| sprite.emission_nits = nits,
            );
    }
}

/// `ShowsThrough[ball].color`; `ShowsThrough[hero] = {}` makes an entity show through in white, `nil` stops it.
impl ScriptComponent for ShowsThrough {
    const NAME: &'static str = "ShowsThrough";

    fn describe(description: &mut ComponentDescription<Self>) {
        description
            .field(
                "color",
                |shows| shows.color,
                |shows, color| shows.color = color,
            )
            .constructed_by(Self::default);
    }
}

/// Describes each optional field of what a volume carries ([`PostProcess`], [`Fog`]), as scripts see it: `nil` where
/// the volume does not name it, and unnamed by writing `nil`.
macro_rules! fields_or_nil {
    ($description:expr, $($field:ident),+ $(,)?) => {
        $description$(.field_or_nil(
            stringify!($field),
            |effect| effect.$field,
            |effect, value| effect.$field = value,
        ))+
    };
}

/// `PostProcess[crypt].saturation = 0.5`; `PostProcess[crypt].saturation = nil` leaves it to the volumes under
/// it; `world.spawn({ Volume = { priority = 100 }, PostProcess = { gain_color = vector.create(4, 0.2, 0.2) } })`
/// flashes the whole screen red, a global volume over every other.
impl ScriptComponent for PostProcess {
    const NAME: &'static str = "PostProcess";

    fn describe(description: &mut ComponentDescription<Self>) {
        fields_or_nil!(
            description,
            exposure_ev100,
            bloom_intensity,
            temperature_k,
            tint,
            lift_base,
            lift_color,
            gamma_base,
            gamma_color,
            gain_base,
            gain_color,
            saturation,
            vignette,
            film_grain,
        )
        .constructed_by(Self::default);
    }
}

/// `Fog[pit].density = 0.8` thickens a pit's mist; `Fog[pit].density = nil` leaves it to the volumes under it;
/// `world.spawn({ Position = p, Volume = { shape = "Sphere", radius_m = 3, margin_m = 1 }, Fog = { density = 0.5 } })`
/// lays a new one.
impl ScriptComponent for Fog {
    const NAME: &'static str = "Fog";

    fn describe(description: &mut ComponentDescription<Self>) {
        fields_or_nil!(description, density, height_m, falloff_m, color)
            .constructed_by(Self::default);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_color_is_a_vector_to_scripts_and_back() {
        let world = World::new();
        let color = Color::new(1.0, 0.6, 0.3);
        let value = color.to_script();
        assert_eq!(value, ScriptValue::Vector(Vec3::new(1.0, 0.6, 0.3)));
        assert_eq!(Color::from_script(&value, &world), Some(color));
        assert_eq!(Color::from_script(&ScriptValue::Number(1.0), &world), None);
    }
}
