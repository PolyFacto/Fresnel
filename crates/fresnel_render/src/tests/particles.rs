//! Tests that draw particles among the sprites and read the pixels back, on the software adapter
//! of the system.

use std::f32::consts::FRAC_PI_2;

use super::*;
use crate::{Blend, Particle, ParticleGroup, Particles};

const WHITE: [u8; 4] = [255, 255, 255, 255];

/// A group of particles drawing the whole `image`, blended by `blend`, sorted among the sprites
/// at `position`.
fn group(image: Handle<Image>, blend: Blend, position: WorldPos) -> ParticleGroup {
    ParticleGroup {
        image,
        region: None,
        blend,
        position,
    }
}

/// A particle at `position`, of `size` reference pixels, its image multiplied by `color`.
fn particle(position: WorldPos, size: f32, color: [f32; 4]) -> Particle {
    Particle {
        position,
        size,
        rotation: 0.0,
        color,
    }
}

/// Inserts into `world` the particles of `groups`, each group with its particles.
fn insert_particles(world: &mut World, groups: &[(ParticleGroup, &[Particle])]) {
    let mut particles = Particles::new();
    for (group, list) in groups {
        particles
            .push_group(*group, list.len())
            .copy_from_slice(list);
    }
    world.insert_resource(particles);
}

/// The linear value of the sRGB channel `channel`, as a particle is coloured with.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a colour channel from 0 to 1 is the same at the precision of `f32`"
)]
fn linear(channel: u8) -> f32 {
    srgb_to_linear(channel) as f32
}

/// The colour that tints a white image into `BLUE`.
fn blue() -> [f32; 4] {
    [0.0, 0.0, linear(BLUE[2]), 1.0]
}

#[test]
fn particle_is_drawn_at_its_place_with_its_tint_and_the_aspect_of_its_region() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    // A sheet of 8×8 pixels: its 2 rows at the top are white, the others blue.
    let mut pixels = WHITE.repeat(16);
    pixels.extend(BLUE.repeat(48));
    assets.write_pixels("sheet.png", 8, 8, &pixels);
    let sheet = assets.load("sheet.png");
    let mut frame = gpu.frame(config());

    // The region is 4 times wider than high: 8×2 reference pixels around the centre of the
    // target, (32, 16).
    let mut world = world(WorldPos::ZERO);
    let tinted = ParticleGroup {
        region: Some(Region::new(0, 0, 8, 2)),
        ..group(sheet, Blend::Alpha, WorldPos::ZERO)
    };
    let color = [0.5, 0.25, 0.0, 1.0];
    insert_particles(
        &mut world,
        &[(tinted, &[particle(WorldPos::ZERO, 8.0, color)])],
    );
    let pixels = gpu.draw(&mut frame, &mut world, &assets.assets, REFERENCE);
    let expected = tonemapped([0.5, 0.25, 0.0]);
    for y in [15, 16] {
        assert_eq!(pixels.at(27, y), BACKGROUND);
        for x in 28..36 {
            assert_close(pixels.at(x, y), expected, &format!("pixel ({x}, {y})"));
        }
        assert_eq!(pixels.at(36, y), BACKGROUND);
    }
    assert_eq!(pixels.at(32, 14), BACKGROUND);
    assert_eq!(pixels.at(32, 17), BACKGROUND);
}

#[test]
fn particle_brighter_than_its_image_reaches_the_hdr_target() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    assets.write("white.png", 4, 4, WHITE);
    let white = assets.load("white.png");
    let mut frame = gpu.frame(config());

    let mut world = world(WorldPos::ZERO);
    let spark = particle(WorldPos::ZERO, 4.0, [4.0, 2.0, 1.0, 1.0]);
    insert_particles(
        &mut world,
        &[(group(white, Blend::Additive, WorldPos::ZERO), &[spark])],
    );
    let pixels = gpu.draw(&mut frame, &mut world, &assets.assets, REFERENCE);
    let drawn = pixels.at(32, 16);
    assert_close(drawn, tonemapped([4.0, 2.0, 1.0]), "spark");
    // Brighter than the white of an image, which is drawn at 241.
    assert!(drawn[0] > 241, "{drawn:?}");
}

#[test]
fn opaque_sprite_in_front_hides_a_particle_and_one_behind_does_not() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    assets.write("red.png", 4, 4, RED);
    assets.write("white.png", 4, 4, WHITE);
    let red = assets.load("red.png");
    let white = assets.load("white.png");
    let mut frame = gpu.frame(config());

    for (sprite, particles) in [(IN_FRONT, BEHIND), (BEHIND, IN_FRONT)] {
        let mut world = world(WorldPos::ZERO);
        world.spawn(Sprite::new(red, sprite));
        // Sorted in front of the sprite, as a group: only the depth buffer can hide it.
        let in_front = WorldPos::new(4.0, 4.0, 4.0);
        insert_particles(
            &mut world,
            &[(
                group(white, Blend::Alpha, in_front),
                &[particle(particles, 4.0, blue())],
            )],
        );
        let pixels = gpu.draw(&mut frame, &mut world, &assets.assets, REFERENCE);
        if sprite == IN_FRONT {
            assert_eq!(pixels.at(32, 24), LIT_RED);
        } else {
            assert_close(pixels.at(32, 24), BLUE, "particle in front");
        }
    }
}

#[test]
fn additive_groups_add_up_whatever_their_order() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    assets.write("white.png", 4, 4, WHITE);
    let white = assets.load("white.png");
    let mut frame = gpu.frame(config());

    let additive = group(white, Blend::Additive, WorldPos::ZERO);
    let opaque = [particle(WorldPos::ZERO, 4.0, [0.25, 0.0, 0.0, 1.0])];
    // Weighed by its opacity: it adds 0.25 too.
    let half = [particle(WorldPos::ZERO, 4.0, [0.5, 0.0, 0.0, 0.5])];
    for groups in [
        [(additive, &opaque[..]), (additive, &half[..])],
        [(additive, &half[..]), (additive, &opaque[..])],
    ] {
        let mut world = world(WorldPos::ZERO);
        insert_particles(&mut world, &groups);
        let pixels = gpu.draw(&mut frame, &mut world, &assets.assets, REFERENCE);
        assert_close(pixels.at(32, 16), tonemapped([0.5, 0.0, 0.0]), "sum");
    }
}

#[test]
fn alpha_particles_of_a_group_are_blended_in_their_order() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    assets.write("white.png", 4, 4, WHITE);
    let white = assets.load("white.png");
    let mut frame = gpu.frame(config());

    let half_red = particle(WorldPos::ZERO, 4.0, [1.0, 0.0, 0.0, 0.5]);
    let half_blue = particle(WorldPos::ZERO, 4.0, [0.0, 0.0, 1.0, 0.5]);
    let alpha = group(white, Blend::Alpha, WorldPos::ZERO);
    // The particle listed last covers half of the one before it.
    for (list, blue_last) in [
        ([half_red, half_blue], true),
        ([half_blue, half_red], false),
    ] {
        let mut world = world(WorldPos::ZERO);
        insert_particles(&mut world, &[(alpha, &list)]);
        let pixels = gpu.draw(&mut frame, &mut world, &assets.assets, REFERENCE);
        let [r, _, b, _] = pixels.at(32, 16);
        assert_eq!(b > r, blue_last, "{:?}", pixels.at(32, 16));
    }
}

#[test]
fn group_is_sorted_among_the_semi_transparent_sprites_by_its_position() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    assets.write("red_glass.png", 4, 4, HALF_RED);
    assets.write("white.png", 4, 4, WHITE);
    let glass = assets.load("red_glass.png");
    let white = assets.load("white.png");
    let mut frame = gpu.frame(config());

    // In front of `IN_FRONT`, and on the same pixel.
    let further_in_front = WorldPos::new(3.0, 3.0, 2.0);
    let half_blue = [0.0, 0.0, linear(BLUE[2]), 0.5];
    // The sprite, the position of the group, the position of its particle, and whether the
    // particle is drawn after the sprite, over it.
    for (sprite, group_position, particle_position, particle_last) in [
        (BEHIND, IN_FRONT, IN_FRONT, true),
        (IN_FRONT, BEHIND, BEHIND, false),
        // Of the same depth: the group is in front.
        (BEHIND, BEHIND, BEHIND, true),
        // The position of the group sorts it, not the one of its particles.
        (IN_FRONT, BEHIND, further_in_front, false),
    ] {
        let mut world = world(WorldPos::ZERO);
        world.spawn(Sprite::new(glass, sprite));
        insert_particles(
            &mut world,
            &[(
                group(white, Blend::Alpha, group_position),
                &[particle(particle_position, 4.0, half_blue)],
            )],
        );
        let pixels = gpu.draw(&mut frame, &mut world, &assets.assets, REFERENCE);
        let [r, _, b, _] = pixels.at(32, 24);
        assert_eq!(
            b > r,
            particle_last,
            "sprite at {sprite:?}, group at {group_position:?}: {:?}",
            pixels.at(32, 24)
        );
    }
}

#[test]
fn rotation_turns_the_particle_clockwise_around_its_centre() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    // 8×2 pixels: red on the left, blue on the right.
    let row = [RED.repeat(4), BLUE.repeat(4)].concat();
    assets.write_pixels("red_blue.png", 8, 2, &row.repeat(2));
    let image = assets.load("red_blue.png");
    let mut frame = gpu.frame(config());

    let draw = |frame: &mut FramePasses, rotation: f32| {
        let mut world = world(WorldPos::ZERO);
        let turned = Particle {
            rotation,
            ..particle(WorldPos::ZERO, 8.0, [1.0; 4])
        };
        insert_particles(
            &mut world,
            &[(group(image, Blend::Alpha, WorldPos::ZERO), &[turned])],
        );
        gpu.draw(frame, &mut world, &assets.assets, REFERENCE)
    };

    // Unturned, from (28, 15) to (36, 17).
    let pixels = draw(&mut frame, 0.0);
    assert_eq!(pixels.at(29, 16), RED);
    assert_eq!(pixels.at(34, 16), BLUE);
    assert_eq!(pixels.at(32, 13), BACKGROUND);

    // A quarter turn clockwise: from (31, 12) to (33, 20), the right end at the bottom.
    let pixels = draw(&mut frame, FRAC_PI_2);
    for x in [31, 32] {
        assert_eq!(pixels.at(x, 13), RED);
        assert_eq!(pixels.at(x, 18), BLUE);
    }
    assert_eq!(pixels.at(29, 16), BACKGROUND);
    assert_eq!(pixels.at(34, 16), BACKGROUND);
    assert_eq!(pixels.at(32, 11), BACKGROUND);
    assert_eq!(pixels.at(32, 20), BACKGROUND);
}

#[test]
fn particle_of_no_size_or_whose_image_is_not_drawn_draws_nothing() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    assets.write("white.png", 4, 4, WHITE);
    let white = assets.load("white.png");
    let missing = assets.assets.load("missing.png");
    let mut frame = gpu.frame(config());

    let visible = [particle(WorldPos::ZERO, 4.0, [1.0; 4])];
    let out_of_the_image = ParticleGroup {
        region: Some(Region::new(2, 2, 4, 4)),
        ..group(white, Blend::Alpha, WorldPos::ZERO)
    };
    for (group, list) in [
        (
            group(white, Blend::Alpha, WorldPos::ZERO),
            [particle(WorldPos::ZERO, 0.0, [1.0; 4])],
        ),
        (group(missing, Blend::Additive, WorldPos::ZERO), visible),
        (out_of_the_image, visible),
    ] {
        let mut world = world(WorldPos::ZERO);
        insert_particles(&mut world, &[(group, &list)]);
        let pixels = gpu.draw(&mut frame, &mut world, &assets.assets, REFERENCE);
        assert_eq!(pixels.at(32, 16), BACKGROUND, "{group:?}");
    }

    // Without a camera, nothing but the background.
    let mut world = World::new();
    insert_particles(
        &mut world,
        &[(group(white, Blend::Alpha, WorldPos::ZERO), &visible)],
    );
    let pixels = gpu.draw(&mut frame, &mut world, &assets.assets, REFERENCE);
    assert_eq!(pixels.at(32, 16), BACKGROUND);
}

#[test]
fn particles_out_of_the_screen_are_left_out() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    assets.write("white.png", 4, 4, WHITE);
    let white = assets.load("white.png");
    let mut pass = gpu.sprite_pass(config());

    // The screen shows 64×32 reference pixels around the camera: 4 tiles along `x` and `y` are
    // 32 pixels below it.
    let mut world = world(WorldPos::ZERO);
    let list = [
        particle(WorldPos::ZERO, 4.0, [1.0; 4]),
        particle(WorldPos::new(4.0, 4.0, 0.0), 4.0, [1.0; 4]),
        particle(WorldPos::new(1.0, 1.0, 0.0), 4.0, [1.0; 4]),
        particle(WorldPos::new(-4.0, 4.0, 0.0), 4.0, [1.0; 4]),
        particle(WorldPos::new(0.0, 0.0, 4.0), 4.0, [1.0; 4]),
    ];
    insert_particles(
        &mut world,
        &[(group(white, Blend::Alpha, WorldPos::ZERO), &list)],
    );
    gpu.prepare(&mut pass, &mut world, &assets.assets, REFERENCE);
    let centres: Vec<[f32; 2]> = pass
        .particle_instances()
        .iter()
        .map(|instance| instance.centre)
        .collect();
    assert_eq!(centres, [[0.0, 0.0], [0.0, 8.0]]);
}

#[test]
fn without_particles_the_frame_is_drawn_as_before() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    assets.write("red.png", 4, 4, RED);
    assets.write("glass.png", 4, 4, HALF_BLUE);
    assets.write("white.png", 4, 4, WHITE);
    let red = assets.load("red.png");
    let glass = assets.load("glass.png");
    let white = assets.load("white.png");
    let mut frame = gpu.frame(config());

    let mut world = world(WorldPos::ZERO);
    world.spawn(Sprite::new(red, BEHIND));
    world.spawn(Sprite::new(glass, IN_FRONT));
    world.spawn(Sprite::new(glass, WorldPos::ZERO));
    let all_pixels = |frame: &mut FramePasses, world: &mut World| {
        let pixels = gpu.draw(frame, world, &assets.assets, REFERENCE);
        (0..REFERENCE.1)
            .map(|y| pixels.row(y, 0..REFERENCE.0))
            .collect::<Vec<_>>()
    };
    let before = all_pixels(&mut frame, &mut world);

    // No particle, then particles that are all out of the screen.
    world.insert_resource(Particles::new());
    assert_eq!(all_pixels(&mut frame, &mut world), before);
    let far = particle(WorldPos::new(100.0, 0.0, 0.0), 4.0, [1.0; 4]);
    insert_particles(
        &mut world,
        &[(
            group(white, Blend::Alpha, WorldPos::new(1.5, 1.5, 0.0)),
            &[far],
        )],
    );
    assert_eq!(all_pixels(&mut frame, &mut world), before);
}
