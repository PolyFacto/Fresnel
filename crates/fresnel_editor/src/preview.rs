//! The entities showing a group being placed where it would stand (ADR 0069): real entities of the edited world,
//! drawn by the renderer as the scene's are, lit, but in no scene: never saved, never selected, gone once placing
//! stops.

use fresnel_assets::set_component;
use fresnel_core::math::Vec3;
use fresnel_ecs::{Entity, World};

use crate::scene_view::Placement;

/// The entities showing the group being placed, and where they show it.
#[derive(Debug, Default)]
pub(crate) struct Preview {
    entities: Vec<Entity>,
    /// Where the group's origin stands, and its quarter turns, as shown.
    shown: Option<(Vec3, u8)>,
}

impl Preview {
    /// Shows `placement` in `world`, if any: its entities appear once it stands somewhere, and follow it; they go
    /// once it is gone, or stands nowhere (dragged out of the view).
    pub(crate) fn follow(&mut self, world: &mut World, placement: Option<&Placement>) {
        let Some(placement) = placement else {
            self.clear(world);
            return;
        };
        let Some(at) = placement.at else {
            self.clear(world);
            return;
        };
        let shown = Some((at, placement.turn));
        if self.shown == shown {
            return;
        }
        if self.entities.is_empty() {
            self.entities = (0..placement.group.len())
                .map(|_| world.spawn(()))
                .collect();
        }
        for (index, &entity) in self.entities.iter().enumerate() {
            for (name, value) in placement.group.placed(index, at, placement.turn) {
                // A component that cannot be given is reported when the group is placed.
                let _ = set_component(world, entity, name, &value);
            }
        }
        self.shown = shown;
    }

    /// Takes the entities shown out of `world`: placing stopped, or another group is placed.
    pub(crate) fn clear(&mut self, world: &mut World) {
        for entity in self.entities.drain(..) {
            // Never despawned elsewhere: no scene holds them.
            let _ = world.despawn(entity);
        }
        self.shown = None;
    }
}

#[cfg(test)]
mod tests {
    use fresnel_app::Position;
    use fresnel_assets::SceneRegistry;

    use super::*;
    use crate::group::Group;

    #[test]
    fn the_preview_follows_the_group_until_placing_stops() {
        let mut registry = SceneRegistry::new();
        registry.register::<Position>();
        let mut world = World::new();
        let copied = world.spawn((Position::new(Vec3::ONE),));
        let group = Group::of_entities(&world, &registry, &[copied]).expect("copied");
        world.insert_resource(registry);
        let mut placement = Placement::new(group, "copy".to_owned());
        let mut preview = Preview::default();
        preview.follow(&mut world, Some(&placement));
        assert_eq!(world.len(), 1, "nowhere yet");

        let at = Vec3::new(2.0, 3.0, 0.0);
        placement.at = Some(at);
        preview.follow(&mut world, Some(&placement));
        assert_eq!(world.len(), 2);
        let shown = preview.entities[0];
        assert_eq!(
            world
                .get::<Position>(shown)
                .map(|position| position.current),
            Some(at)
        );

        preview.follow(&mut world, None);
        assert_eq!(world.len(), 1, "gone");
    }
}
