//! The scenes of a game: the types of the engine they hold, and their spawn, once per frame.

use fresnel_anim::Animator;
use fresnel_assets::Assets;
use fresnel_ecs::{TypeRegistry, World};
use fresnel_physics::{Collider, Gravity, Sensor, Velocity};
use fresnel_render::{AmbientLight, Camera, Light, PostProcessVolume, Sprite};
use fresnel_scene::{Include, Scenes};
use fresnel_spatial::Position;

/// The registry of the types the scenes of every game may hold: the components and the resources
/// of the engine that are serialised, to which a game adds its own.
///
/// [`Scenes`] adds [`Include`] and [`Position`] itself: they are registered here too, so that a
/// game that registers another type under their names panics when it does, not when it starts.
pub(crate) fn engine_scene_types() -> TypeRegistry {
    let mut types = TypeRegistry::new();
    types
        .register_component::<Position>()
        .register_component::<Include>()
        .register_component::<Collider>()
        .register_component::<Velocity>()
        .register_component::<Gravity>()
        .register_component::<Sensor>()
        .register_component::<Sprite>()
        .register_component::<Animator>()
        .register_component::<Camera>()
        .register_component::<Light>()
        .register_component::<PostProcessVolume>()
        .register_resource::<AmbientLight>();
    types
}

/// Spawns the scenes of `world` whose files are loaded, and spawns again those whose files
/// changed, after the update of the assets.
///
/// # Panics
///
/// Panics if a system removed the `Scenes` or the `Assets` of the engine.
pub(crate) fn update_scenes(world: &mut World) {
    // Out of the world while they spawn into it.
    let mut scenes = world
        .remove_resource::<Scenes>()
        .expect("the systems of the game do not remove the `Scenes` of the engine");
    let mut assets = world
        .remove_resource::<Assets>()
        .expect("the systems of the game do not remove the `Assets` of the engine");
    scenes.update(world, &mut assets);
    world.insert_resource(assets);
    world.insert_resource(scenes);
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use fresnel_anim::Animation;
    use fresnel_assets::AssetConfig;
    use fresnel_assets::Image;
    use fresnel_ecs::{Entity, TICK_DURATION};
    use fresnel_input::Input;
    use fresnel_jobs::{JobConfig, JobSystem};
    use fresnel_math::{Vec2, Vec3, WorldPos};
    use fresnel_physics::{Physics, PhysicsConfig};
    use fresnel_render::{ExposureOverrides, Orientation, VolumeShape};
    use fresnel_scene::{Scene, SceneLoader, SceneState};
    use fresnel_spatial::{SpatialConfig, SpatialIndex};

    use super::*;
    use crate::app::{add_engine_frame_end, add_engine_tick_end, engine_schedules};
    use crate::game_loop::GameLoop;

    /// A ground, a wall, a crate that falls onto the ground, and a character that walks into the
    /// wall: every component of the physics, written by their names.
    const LEVEL: &str = r#"(
    entities: {
        0: {
            "position": (0.0, 0.0, -1.0),
            "collider": (shape: Rect(half_size: (10.0, 10.0)), height: 1.0),
        },
        1: {
            "position": (3.0, 0.0, 0.0),
            "collider": (shape: Rect(half_size: (0.5, 5.0))),
        },
        2: {
            "position": (-3.0, 0.0, 2.0),
            "collider": (shape: Rect(half_size: (0.5, 0.5)), height: 1.0),
            "gravity": (),
        },
        3: {
            "position": (0.0, 0.0, 0.0),
            "collider": (shape: Circle(radius: 0.5), height: 1.5),
            "velocity": ((4.0, 0.0)),
            "gravity": (),
            "sensor": (shape: Circle(radius: 1.0)),
        },
    },
)"#;

    const EPSILON: f32 = 1e-3;

    /// The world of a game whose `Scenes` spawn the scene `level.scene`, written with `text` in
    /// a temporary folder, and the identifier of that scene, once it is no longer loading.
    fn world_with_level(text: &str, jobs: &Arc<JobSystem>) -> (World, fresnel_scene::SceneId) {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("level.scene"), text).unwrap();
        let mut assets = Assets::new(Arc::clone(jobs), AssetConfig::new(folder.path())).unwrap();
        assets.register_loader(SceneLoader);
        let mut scenes = Scenes::new(engine_scene_types());
        let level = scenes.spawn(assets.load::<Scene>("level.scene"));
        let mut world = World::new();
        world.insert_resource(assets);
        world.insert_resource(scenes);

        let start = Instant::now();
        while world.resource::<Scenes>().unwrap().state(level) == Some(SceneState::Loading) {
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(10));
            world.resource_mut::<Assets>().unwrap().update();
            update_scenes(&mut world);
        }
        (world, level)
    }

    #[test]
    fn a_scene_loaded_from_its_file_is_moved_by_the_physics_of_the_game_loop() {
        let jobs = Arc::new(JobSystem::new(JobConfig { worker_count: 1 }).unwrap());
        let (mut world, level) = world_with_level(LEVEL, &jobs);
        let scenes = world.resource::<Scenes>().unwrap();
        assert_eq!(scenes.state(level), Some(SceneState::Spawned));
        let [_ground, wall, crate_, character]: [Entity; 4] =
            scenes.entities(level).try_into().unwrap();

        world.insert_resource(SpatialIndex::new(SpatialConfig::default()));
        world.insert_resource(Physics::new(
            SpatialConfig::default(),
            PhysicsConfig::default(),
        ));
        let (mut tick, mut frame) = engine_schedules();
        add_engine_tick_end(&mut tick);
        add_engine_frame_end(&mut frame);
        let mut game = GameLoop::new(world, Input::new(), tick, frame);
        for _ in 0..60 {
            game.run_frame(&[], TICK_DURATION, &jobs);
        }

        let world = game.world_mut();
        // The crate fell onto the ground, and stands on it.
        let crate_position = world.get::<Position>(crate_).unwrap().current;
        assert!(crate_position.0.z.abs() < EPSILON, "{crate_position:?}");
        assert!(world.get::<Gravity>(crate_).unwrap().on_ground());
        // The character walked into the wall, and stopped against it.
        let character_position = world.get::<Position>(character).unwrap().current;
        assert!(
            (character_position.0.x - 2.0).abs() < 0.01,
            "{character_position:?}"
        );
        assert!(world.get::<Gravity>(character).unwrap().on_ground());
        // Its sensor finds the wall within its reach.
        assert!(
            world
                .get::<Sensor>(character)
                .unwrap()
                .inside()
                .contains(&wall)
        );
    }

    #[test]
    fn a_scene_of_a_type_not_registered_fails_and_leaves_the_world_as_it_was() {
        let jobs = Arc::new(JobSystem::new(JobConfig { worker_count: 1 }).unwrap());
        let text = r#"(entities: { 0: { "position": (0.0, 0.0, 0.0), "health": (10) } })"#;
        let (mut world, level) = world_with_level(text, &jobs);
        assert_eq!(
            world.resource::<Scenes>().unwrap().state(level),
            Some(SceneState::Failed)
        );
        assert_eq!(world.query::<&Position>().count(), 0);
    }

    #[test]
    fn a_scene_of_post_processing_volumes_is_loaded_and_saved() {
        let jobs = Arc::new(JobSystem::new(JobConfig { worker_count: 1 }).unwrap());
        let text = r#"(
    entities: {
        0: {
            "post_process_volume": (exposure: (ev: Some(0.5))),
        },
        1: {
            "position": (10.0, 6.0, 0.0),
            "post_process_volume": (
                shape: Circle(radius: 4.0),
                priority: 1.0,
                blend_distance: 2.0,
                exposure: (ev: Some(-1.0)),
            ),
        },
    },
)"#;
        let (world, level) = world_with_level(text, &jobs);
        let scenes = world.resource::<Scenes>().unwrap();
        assert_eq!(scenes.state(level), Some(SceneState::Spawned));
        let [global, cave]: [Entity; 2] = scenes.entities(level).try_into().unwrap();
        let exposure = |ev| ExposureOverrides { ev: Some(ev) };
        assert_eq!(
            world.get::<PostProcessVolume>(global),
            Some(&PostProcessVolume {
                exposure: exposure(0.5),
                ..PostProcessVolume::default()
            })
        );
        assert_eq!(
            world.get::<PostProcessVolume>(cave),
            Some(&PostProcessVolume {
                exposure: exposure(-1.0),
                ..PostProcessVolume::new(VolumeShape::Circle { radius: 4.0 })
                    .with_priority(1.0)
                    .with_blend_distance(2.0)
            })
        );

        let saved = scenes
            .save(&world, world.resource::<Assets>().unwrap())
            .unwrap();
        assert!(saved.contains(r#""post_process_volume": ("#), "{saved}");
    }

    #[test]
    fn a_scene_of_sprites_animators_cameras_and_lights_is_loaded_and_saved() {
        let jobs = Arc::new(JobSystem::new(JobConfig { worker_count: 1 }).unwrap());
        let text = r#"(
    resources: {
        "ambient_light": (sky: (190, 210, 255), ground: (90, 75, 60), intensity: 0.6),
    },
    entities: {
        0: {
            "position": (2.0, 3.0, 0.0),
            "sprite": (image: "images/hero.png", anchor: (0.5, 1.0)),
            "animator": (animation: "anims/hero_walk.anim", facing: (0.0, 1.0)),
        },
        1: {
            "position": (0.0, 0.0, 0.0),
            "sprite": (
                image: "images/floor.png",
                normal_map: Some("images/floor_normal.png"),
                orm_map: Some("images/floor_orm.png"),
                orientation: Flat,
            ),
        },
        2: {
            "camera": (position: (8.0, 8.0, 0.0)),
        },
        3: {
            "position": (4.0, 4.0, 0.0),
            "light": (
                kind: Point(reach: 6.0),
                color: (255, 170, 90),
                intensity: 2.5,
                offset: (0.0, 0.0, 1.5),
            ),
        },
    },
)"#;
        let (mut world, level) = world_with_level(text, &jobs);
        assert_eq!(
            world.resource::<Scenes>().unwrap().state(level),
            Some(SceneState::Spawned)
        );
        let [hero, floor, camera, torch]: [Entity; 4] = world
            .resource::<Scenes>()
            .unwrap()
            .entities(level)
            .try_into()
            .unwrap();
        let assets = world.resource_mut::<Assets>().unwrap();
        let hero_image = assets.load::<Image>("images/hero.png");
        let floor_image = assets.load::<Image>("images/floor.png");
        let floor_normal = assets.load::<Image>("images/floor_normal.png");
        let floor_orm = assets.load::<Image>("images/floor_orm.png");
        let walk = assets.load::<Animation>("anims/hero_walk.anim");

        assert_eq!(
            world.get::<Sprite>(hero),
            Some(&Sprite::new(hero_image, WorldPos::ZERO).with_anchor(Vec2::new(0.5, 1.0)))
        );
        assert_eq!(
            world.get::<Animator>(hero),
            Some(&Animator::new(walk).with_facing(Vec2::Y))
        );
        assert_eq!(
            world.get::<Sprite>(floor),
            Some(
                &Sprite::new(floor_image, WorldPos::ZERO)
                    .with_normal_map(floor_normal)
                    .with_orm_map(floor_orm)
                    .with_orientation(Orientation::Flat)
            )
        );
        assert_eq!(
            world.resource::<AmbientLight>(),
            Some(&AmbientLight::new([190, 210, 255], [90, 75, 60], 0.6))
        );
        assert_eq!(
            world.get::<Camera>(camera),
            Some(&Camera::new(WorldPos::new(8.0, 8.0, 0.0)))
        );
        assert_eq!(
            world.get::<Light>(torch),
            Some(&Light::point([255, 170, 90], 2.5, 6.0).with_offset(Vec3::new(0.0, 0.0, 1.5)))
        );

        let scenes = world.resource::<Scenes>().unwrap();
        let saved = scenes
            .save(&world, world.resource::<Assets>().unwrap())
            .unwrap();
        for written in [
            r#"image: "images/hero.png""#,
            r#"image: "images/floor.png""#,
            r#"animation: "anims/hero_walk.anim""#,
            r#""camera": ("#,
            r#"normal_map: Some("images/floor_normal.png")"#,
            r#"orm_map: Some("images/floor_orm.png")"#,
            r#""ambient_light": ("#,
            r#""light": ("#,
        ] {
            assert!(saved.contains(written), "{written} in {saved}");
        }
    }
}
