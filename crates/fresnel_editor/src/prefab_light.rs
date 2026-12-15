//! The light a prefab opened alone is shown under (ADR 0075). A scene brings its own ambient light (the hole's
//! night); a prefab has none, and would show under whatever the renderer falls back to. The editor gives it one of
//! its own, as the View menu chooses: neutral, the sprites as they were drawn at the frame's exposure; or none, the
//! dark, where only the prefab's lights and glows show, as in a dark game. The light is an entity of the edited world
//! in no scene: never saved, never listed, never selected. A prefab holding its own ambient light is shown under it.

use fresnel_ecs::{Entity, World};
use fresnel_render::{AmbientLight, Exposure, FramePostProcess};
use fresnel_volumes::Volume;

use crate::scene_entities::SceneEntities;

/// The light a prefab opened alone is shown under.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum PrefabLighting {
    /// A white light all around, the sprites as they were drawn at the frame's exposure.
    #[default]
    Neutral,
    /// No light but the prefab's own: its lights and glows as a dark scene shows them.
    Dark,
}

impl PrefabLighting {
    /// Every lighting, in the order the View menu lists them.
    pub(crate) const ALL: [Self; 2] = [Self::Neutral, Self::Dark];

    /// What the View menu calls it.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Neutral => "Neutral",
            Self::Dark => "In the dark",
        }
    }

    /// The ambient light it gives, at `exposure`.
    fn ambient(self, exposure: Exposure) -> AmbientLight {
        let neutral = AmbientLight::neutral(exposure);
        match self {
            Self::Neutral => neutral,
            Self::Dark => AmbientLight {
                illuminance_lux: Some(0.0),
                ..neutral
            },
        }
    }
}

/// The editor's own ambient light, while a prefab shows.
#[derive(Debug, Default)]
pub(crate) struct PrefabLight {
    /// The entity holding it, and the light it holds.
    shown: Option<(Entity, AmbientLight)>,
}

impl PrefabLight {
    /// Lights `world` as `lighting` says, at the frame's exposure, unless one of the open document's `entities`
    /// holds an ambient light of its own (a volume's is a place's, which the editor's light shows under); takes the light away when `lighting` is `None`: no prefab open.
    pub(crate) fn follow(
        &mut self,
        world: &mut World,
        lighting: Option<PrefabLighting>,
        entities: &SceneEntities,
    ) {
        let has_own = entities.iter().any(|(_, entity)| {
            world.get::<AmbientLight>(entity).is_some() && world.get::<Volume>(entity).is_none()
        });
        let wanted = lighting.filter(|_| !has_own).map(|lighting| {
            lighting.ambient(
                world
                    .resource::<FramePostProcess>()
                    .map_or_else(Exposure::default, FramePostProcess::exposure),
            )
        });
        match (wanted, self.shown) {
            (None, None) => {}
            (None, Some(_)) => self.clear(world),
            (Some(light), Some((entity, shown))) => {
                if light != shown
                    && let Some(held) = world.get_mut::<AmbientLight>(entity)
                {
                    *held = light;
                    self.shown = Some((entity, light));
                }
            }
            (Some(light), None) => self.shown = Some((world.spawn((light,)), light)),
        }
    }

    /// Takes the light out of `world`.
    pub(crate) fn clear(&mut self, world: &mut World) {
        if let Some((entity, _)) = self.shown.take() {
            // Never despawned elsewhere: no scene holds it.
            let _ = world.despawn(entity);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Entity indices the tests' small worlds use.
    const TEST_INDICES: u32 = 8;

    /// The ambient lights of `world`.
    fn lights(world: &World) -> Vec<AmbientLight> {
        (0..TEST_INDICES)
            .filter_map(|index| world.entity_at(index))
            .filter_map(|entity| world.get::<AmbientLight>(entity).copied())
            .collect()
    }

    #[test]
    fn a_prefab_shows_under_the_lighting_chosen_until_it_closes() {
        let mut world = World::new();
        let frame = FramePostProcess {
            exposure_ev100: 4.0,
            ..FramePostProcess::DEFAULT
        };
        world.insert_resource(frame);
        let exposure = frame.exposure();
        let mut light = PrefabLight::default();
        let none = SceneEntities::default();
        light.follow(&mut world, Some(PrefabLighting::Neutral), &none);
        assert_eq!(lights(&world), [AmbientLight::neutral(exposure)]);

        light.follow(&mut world, Some(PrefabLighting::Dark), &none);
        let dark = lights(&world);
        assert_eq!(dark.len(), 1);
        assert_eq!(dark[0].illuminance_lux, Some(0.0));

        light.follow(&mut world, None, &none);
        assert!(lights(&world).is_empty());
    }

    #[test]
    fn a_prefab_holding_its_own_ambient_light_shows_under_it() {
        let mut world = World::new();
        let own = AmbientLight {
            illuminance_lux: Some(2.0),
            ..AmbientLight::default()
        };
        let entity = world.spawn((own,));
        let entities = SceneEntities::from_numbered(vec![(1, entity)]);
        let mut light = PrefabLight::default();
        light.follow(&mut world, Some(PrefabLighting::Neutral), &entities);
        assert_eq!(lights(&world), [own]);
    }
}
