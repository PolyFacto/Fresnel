//! Tests of the emitters in the formats of the ECS: their settings written and read, their image
//! as a path, the defaults of the settings left out, and the values out of range refused.

mod support;

use std::time::Duration;

use fresnel_ecs::{TypeRegistry, World};
use fresnel_jobs::{JobConfig, JobSystem};
use fresnel_math::{IsoProjection, Vec2, Vec3, WorldPos};
use fresnel_particles::{Emitter, simulate_particles};
use fresnel_render::{Blend, Particles, Region};
use support::TestAssets;

fn emitter_types() -> TypeRegistry {
    let mut types = TypeRegistry::new();
    types.register_component::<Emitter>();
    types
}

/// The emitter of the only entity of `world`, cloned.
fn only_emitter(world: &mut World) -> Emitter {
    let emitters: Vec<Emitter> = world.query::<&Emitter>().cloned().collect();
    let [emitter] = &emitters[..] else {
        panic!("one emitter is read, not {}", emitters.len());
    };
    emitter.clone()
}

/// An emitter whose every setting differs from its default, with live particles.
fn busy_emitter(assets: &mut TestAssets) -> Emitter {
    let mut emitter = Emitter::new(assets.image("particles/spark.png"))
        .with_region(Region::new(16, 0, 16, 16))
        .with_blend(Blend::Additive)
        .with_rate(40.0)
        .with_max_particles(200)
        .with_position(WorldPos::new(1.0, 2.0, 0.5))
        .with_spawn_radius(0.25)
        .with_lifetime(0.4, 0.8)
        .with_velocity(Vec3::new(0.0, 0.0, 3.0), Vec3::new(2.0, 2.0, 1.0))
        .with_acceleration(Vec3::new(0.0, 0.0, -9.8))
        .with_drag(0.5)
        .with_rotation(-0.5, 0.5)
        .with_spin(-2.0, 2.0)
        .with_size(24.0, 4.0)
        .with_color([4.0, 2.0, 0.6, 1.0], [2.0, 0.4, 0.1, 0.0]);
    emitter.burst(10);
    let jobs = JobSystem::new(JobConfig { worker_count: 0 }).unwrap();
    let projection = IsoProjection::new(Vec2::new(128.0, 64.0), 64.0);
    simulate_particles(
        std::slice::from_mut(&mut emitter),
        &mut Particles::new(),
        &jobs,
        &projection,
        Duration::from_millis(100),
    );
    assert!(!emitter.is_empty());
    emitter
}

#[test]
fn emitters_go_through_both_formats_without_their_particles() {
    let mut assets = TestAssets::new();
    let mut world = World::new();
    world.spawn(busy_emitter(&mut assets));
    let text = assets.assets.writing(|| world.to_text()).unwrap();
    assert!(text.contains(r#""emitter": ("#), "{text}");
    assert!(text.contains(r#"image: "particles/spark.png""#), "{text}");
    assert!(text.contains("blend: Additive"), "{text}");

    let mut copy = World::new();
    assets
        .assets
        .reading(|| copy.read_text(&text, &emitter_types()))
        .unwrap();
    assert!(
        only_emitter(&mut copy).is_empty(),
        "an emitter read has no particles"
    );
    let copy_text = assets.assets.writing(|| copy.to_text()).unwrap();
    assert_eq!(copy_text, text);

    let bytes = assets.assets.writing(|| world.to_binary()).unwrap();
    let mut copy = World::new();
    assets
        .assets
        .reading(|| copy.read_binary(&bytes, &emitter_types()))
        .unwrap();
    assert!(only_emitter(&mut copy).is_empty());
    let copy_text = assets.assets.writing(|| copy.to_text()).unwrap();
    assert_eq!(copy_text, text);
}

#[test]
fn an_emitter_read_with_only_its_image_takes_the_defaults() {
    let mut assets = TestAssets::new();
    let text = r#"(entities: { 0: { "emitter": (image: "smoke.png") } })"#;
    let mut world = World::new();
    assets
        .assets
        .reading(|| world.read_text(text, &emitter_types()))
        .unwrap();
    let read = assets.assets.writing(|| world.to_text()).unwrap();

    let mut expected = World::new();
    expected.spawn(Emitter::new(assets.image("smoke.png")));
    let expected = assets.assets.writing(|| expected.to_text()).unwrap();
    assert_eq!(read, expected);

    let emitter = only_emitter(&mut world);
    assert_eq!(emitter.blend, Blend::Alpha);
    assert_eq!(emitter.rate, 10.0);
    assert_eq!(emitter.max_particles, 1_000);
    assert_eq!(emitter.lifetime, (1.0, 1.0));
    assert_eq!(emitter.velocity, Vec3::new(0.0, 0.0, 1.0));
    assert_eq!(emitter.size, (32.0, 32.0));
    assert_eq!(emitter.color, ([1.0; 4], [1.0; 4]));
}

#[test]
fn values_out_of_range_are_refused() {
    let mut assets = TestAssets::new();
    for (settings, error) in [
        ("rate: -1.0", "rate"),
        ("lifetime: (2.0, 1.0)", "lifetime"),
        ("lifetime: (0.0, 1.0)", "lifetime"),
        ("spawn_radius: -0.5", "spawn radius"),
        ("drag: inf", "drag"),
        ("velocity: (NaN, 0.0, 0.0)", "velocity"),
        ("size: (-1.0, 4.0)", "sizes"),
        (
            "color: ((1.0, 1.0, 1.0, 1.0), (1.0, -1.0, 1.0, 1.0))",
            "colours",
        ),
    ] {
        let text =
            format!(r#"(entities: {{ 0: {{ "emitter": (image: "smoke.png", {settings}) }} }})"#);
        let mut world = World::new();
        let result = assets
            .assets
            .reading(|| world.read_text(&text, &emitter_types()));
        let message = result.expect_err(settings).to_string();
        assert!(message.contains(error), "{settings}: {message}");
    }

    // An endless lifetime is valid.
    let text = r#"(entities: { 0: { "emitter": (image: "smoke.png", lifetime: (1.0, inf)) } })"#;
    let mut world = World::new();
    assets
        .assets
        .reading(|| world.read_text(text, &emitter_types()))
        .unwrap();
}
