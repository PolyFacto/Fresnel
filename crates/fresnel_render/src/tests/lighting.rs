//! Tests that draw sprites lit by the ambient light, through their normal maps and their ORM
//! maps, and read the pixels back, on the software adapter of the system. The maps are generated
//! here, and the pixels compared with the PBR model of `pbr.wgsl`, written again below.

use fresnel_math::Vec3;

use super::*;
use crate::material::{default_normal, world_up};
use crate::{AmbientLight, DEFAULT_ORM, normal_map_texel};

/// A direction, or a linear colour.
pub(super) type Triple = [f64; 3];

/// The reflectance of the surfaces that are not metallic, `DIELECTRIC_REFLECTANCE` in
/// `pbr.wgsl`.
pub(super) const DIELECTRIC_REFLECTANCE: f64 = 0.04;
/// The horizon of a mirror, `MIRROR_HORIZON` in `pbr.wgsl`.
const MIRROR_HORIZON: f64 = 0.05;
/// The smallest facing, `MIN_FACING` in `pbr.wgsl`.
pub(super) const MIN_FACING: f64 = 1.0e-4;

/// An ambient light whose sky and ground are far apart, so that the normals show.
const RED_SKY_BLUE_GROUND: AmbientLight = AmbientLight {
    sky: [255, 0, 0],
    ground: [0, 0, 255],
    intensity: 1.0,
};

/// A grey image, lit as it is by a white light.
pub(super) const GREY: [u8; 4] = [200, 200, 200, 255];

pub(super) fn dot(a: Triple, b: Triple) -> f64 {
    a.into_iter().zip(b).map(|(a, b)| a * b).sum()
}

pub(super) fn scaled(a: Triple, factor: f64) -> Triple {
    a.map(|value| value * factor)
}

fn mix(a: Triple, b: Triple, weight: f64) -> Triple {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * weight)
}

pub(super) fn to_triple(vector: Vec3) -> Triple {
    vector.to_array().map(f64::from)
}

/// The direction up of the world of the tests, in the space of the camera.
fn up() -> Triple {
    to_triple(world_up(&config().projection))
}

/// The normal the texel `texel` of a normal map gives, as `decode_normal` in `pbr.wgsl`.
pub(super) fn decode(texel: [u8; 4]) -> Triple {
    let normal = [texel[0], texel[1], texel[2]].map(|t| f64::from(t) / 255.0 * 2.0 - 1.0);
    scaled(normal, 1.0 / dot(normal, normal).sqrt())
}

/// The light of `ambient` from `direction`, through a horizon of `horizon`, as `hemisphere` in
/// `pbr.wgsl`.
fn hemisphere(ambient: &AmbientLight, direction: Triple, horizon: f64) -> Triple {
    let linear = |color: [u8; 3]| color.map(|c| srgb_to_linear(c) * f64::from(ambient.intensity));
    let sky = (0.5 + 0.5 * dot(direction, up()) / horizon).clamp(0.0, 1.0);
    mix(linear(ambient.ground), linear(ambient.sky), sky)
}

/// The light a pixel of the sRGB colour `albedo`, of `normal` and of the ORM texel `orm` sends
/// towards the camera, lit by `ambient`, as `ambient_light` in `pbr.wgsl`.
pub(super) fn lit(albedo: [u8; 3], normal: Triple, orm: [u8; 3], ambient: &AmbientLight) -> Triple {
    let albedo = albedo.map(srgb_to_linear);
    let [occlusion, roughness, metallic] = orm.map(|value| f64::from(value) / 255.0);
    let facing = normal[2].max(MIN_FACING);
    let reflectance = mix([DIELECTRIC_REFLECTANCE; 3], albedo, metallic);
    // The analytic approximation of the split sum of Karis.
    let r = [0, 1, 2, 3]
        .map(|i| roughness * [-1.0, -0.0275, -0.572, 0.022][i] + [1.0, 0.0425, 1.04, -0.04][i]);
    let a004 = (r[0] * r[0]).min((-9.28 * facing).exp2()) * r[0] + r[1];
    let (scale, bias) = (-1.04 * a004 + r[2], 1.04 * a004 + r[3]);
    let reflected = reflectance.map(|f| f * scale + bias);
    let irradiance = hemisphere(ambient, normal, 1.0);
    let mirror = [0, 1, 2].map(|i| 2.0 * normal[2] * normal[i] - [0.0, 0.0, 1.0][i]);
    let horizon = MIRROR_HORIZON + (1.0 - MIRROR_HORIZON) * roughness;
    let radiance = hemisphere(ambient, mirror, horizon);
    [0, 1, 2].map(|i| {
        let diffuse = albedo[i] * (1.0 - metallic) * (1.0 - reflected[i]) * irradiance[i];
        (diffuse + reflected[i] * radiance[i]) * occlusion
    })
}

/// The light a pixel of the sRGB colour `albedo`, upright and without maps, sends towards the
/// camera, lit by the default ambient light.
pub(super) fn lit_by_default(albedo: [u8; 3]) -> Triple {
    let normal = decode(normal_map_texel(Vec3::Z));
    let orm = [DEFAULT_ORM[0], DEFAULT_ORM[1], DEFAULT_ORM[2]];
    lit(albedo, normal, orm, &AmbientLight::default())
}

/// The red, green and blue of an RGBA colour.
pub(super) fn rgb(color: [u8; 4]) -> [u8; 3] {
    [color[0], color[1], color[2]]
}

/// Draws `sprites` lit by `ambient`, if any, through a camera at the origin, at the reference
/// resolution.
fn draw_lit(
    assets: &TestAssets,
    ambient: Option<AmbientLight>,
    sprites: impl IntoIterator<Item = Sprite>,
) -> crate::test_support::Pixels {
    let gpu = Gpu::shared();
    let mut frame = gpu.frame(config());
    let mut world = world(WorldPos::ZERO);
    if let Some(ambient) = ambient {
        world.insert_resource(ambient);
    }
    for sprite in sprites {
        world.spawn(sprite);
    }
    gpu.draw(&mut frame, &mut world, &assets.assets, REFERENCE)
        .exact()
}

#[test]
fn the_default_light_shows_the_images_almost_as_they_are() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    // Three rows of 256 pixels, one per value `v`: greys, reds, and colours that mix green and
    // blue.
    let rows: [fn(u8) -> [u8; 4]; 3] = [
        |v| [v, v, v, 255],
        |v| [v, 0, 0, 255],
        |v| [0, v, u8::MAX - v, 255],
    ];
    let pixels: Vec<u8> = rows
        .iter()
        .flat_map(|row| (0..=u8::MAX).flat_map(row))
        .collect();
    assets.write_pixels("ramp.png", 256, 3, &pixels);
    let ramp = assets.load("ramp.png");
    let mut frame = gpu.frame(config());

    // A target 256 pixels wide, at the scale of the reference resolution: the camera is at the
    // pixel (128, 16), and the top left corner of the image, at (-8, 8, 0), at the pixel (0, 16).
    let mut world = world(WorldPos::ZERO);
    world.spawn(Sprite::new(ramp, WorldPos::new(-8.0, 8.0, 0.0)).with_anchor(Vec2::ZERO));
    let drawn = gpu
        .draw(&mut frame, &mut world, &assets.assets, (256, 32))
        .exact();
    for (y, row) in (16..).zip(rows) {
        for v in 0..=u8::MAX {
            let expected = tonemapped(lit_by_default(rgb(row(v))));
            assert_close(
                drawn.at(u32::from(v), y),
                expected,
                &format!("row {y}, value {v}"),
            );
        }
    }
    // The greys and the reds grow with their value.
    for y in [16, 17] {
        let row = drawn.row(y, 0..256);
        assert!(
            row.windows(2).all(|pair| pair[0][0] <= pair[1][0]),
            "row {y}"
        );
    }
    for (image, shown) in [(RED, LIT_RED), (BLUE, LIT_BLUE)] {
        assert_eq!(tonemapped(lit_by_default(rgb(image))), shown);
    }
}

#[test]
fn a_world_without_an_ambient_light_is_lit_by_the_default_one() {
    let mut assets = TestAssets::new();
    assets.write("grey.png", 4, 4, GREY);
    let grey = assets.load("grey.png");
    let sprite = Sprite::new(grey, WorldPos::ZERO);
    let without = draw_lit(&assets, None, [sprite]);
    let default = draw_lit(&assets, Some(AmbientLight::default()), [sprite]);
    assert_eq!(without.row(15, 28..36), default.row(15, 28..36));
    assert_close(
        without.at(32, 16),
        tonemapped(lit_by_default(rgb(GREY))),
        "grey",
    );
}

#[test]
fn an_ambient_light_turned_off_leaves_the_sprites_black_over_the_background() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    assets.write("grey.png", 4, 4, GREY);
    let grey = assets.load("grey.png");
    let mut frame = gpu.frame(RenderConfig {
        clear_color: [10, 20, 30],
        ..config()
    });
    let mut world = world(WorldPos::ZERO);
    world.insert_resource(AmbientLight::uniform([255; 3], 0.0));
    world.spawn(Sprite::new(grey, WorldPos::ZERO));
    let pixels = gpu.draw(&mut frame, &mut world, &assets.assets, REFERENCE);
    assert_eq!(pixels.at(32, 16), BACKGROUND);
    assert_eq!(pixels.at(20, 16), [10, 20, 30, 255]);
}

#[test]
fn flat_and_upright_sprites_face_their_default_directions() {
    let mut assets = TestAssets::new();
    assets.write("grey.png", 4, 4, GREY);
    let grey = assets.load("grey.png");
    let projection = config().projection;
    let default_orm = rgb(DEFAULT_ORM);
    let mut shown = Vec::new();
    for orientation in [Orientation::Flat, Orientation::Upright] {
        let sprite = Sprite::new(grey, WorldPos::ZERO).with_orientation(orientation);
        let pixel = draw_lit(&assets, Some(RED_SKY_BLUE_GROUND), [sprite]).at(32, 16);
        let normal = decode(normal_map_texel(default_normal(&projection, orientation)));
        let expected = tonemapped(lit(rgb(GREY), normal, default_orm, &RED_SKY_BLUE_GROUND));
        assert_close(pixel, expected, &format!("{orientation:?}"));
        shown.push(pixel);
    }
    // The floor faces the sky; the upright sprite faces the camera, and sees some of the ground.
    let [flat, upright] = [shown[0], shown[1]];
    assert!(flat[0] > upright[0] && flat[2] < upright[2], "{shown:?}");
    assert!(upright[2] > 0, "{shown:?}");
}

#[test]
fn normal_map_turns_the_pixels_towards_the_sky_or_the_ground() {
    let mut assets = TestAssets::new();
    assets.write("grey.png", 4, 4, GREY);
    let up = world_up(&config().projection);
    // The two columns on the left face up the world, the two on the right down.
    let row = [[normal_map_texel(up); 2], [normal_map_texel(-up); 2]].concat();
    assets.write_pixels("normal.png", 4, 4, &row.repeat(4).concat());
    let grey = assets.load("grey.png");
    let normal = assets.load("normal.png");

    // The sprite covers the pixels 30 to 33 of the rows 14 to 17.
    let sprite = Sprite::new(grey, WorldPos::ZERO).with_normal_map(normal);
    let pixels = draw_lit(&assets, Some(RED_SKY_BLUE_GROUND), [sprite]);
    for (x, direction) in [(31, up), (32, -up)] {
        let normal = decode(normal_map_texel(direction));
        let expected = tonemapped(lit(
            rgb(GREY),
            normal,
            rgb(DEFAULT_ORM),
            &RED_SKY_BLUE_GROUND,
        ));
        assert_close(pixels.at(x, 16), expected, &format!("column {x}"));
    }
    let [sky, ground] = [pixels.at(31, 16), pixels.at(32, 16)];
    assert!(
        sky[0] > sky[2] && ground[2] > ground[0],
        "{sky:?} {ground:?}"
    );
}

#[test]
fn maps_of_the_default_values_draw_as_without_maps() {
    let mut assets = TestAssets::new();
    assets.write("grey.png", 4, 4, GREY);
    assets.write("orm.png", 4, 4, DEFAULT_ORM);
    let projection = config().projection;
    for orientation in [Orientation::Flat, Orientation::Upright] {
        let name = format!("normal_{orientation:?}.png");
        let texel = normal_map_texel(default_normal(&projection, orientation));
        assets.write(&name, 4, 4, texel);
    }
    let grey = assets.load("grey.png");
    let orm = assets.load("orm.png");
    for orientation in [Orientation::Flat, Orientation::Upright] {
        let normal = assets.load(&format!("normal_{orientation:?}.png"));
        let bare = Sprite::new(grey, WorldPos::ZERO).with_orientation(orientation);
        let mapped = bare.with_normal_map(normal).with_orm_map(orm);
        let [bare, mapped] = [bare, mapped]
            .map(|sprite| draw_lit(&assets, Some(RED_SKY_BLUE_GROUND), [sprite]).row(16, 28..36));
        assert_eq!(bare, mapped, "{orientation:?}");
    }
}

#[test]
fn metallic_surfaces_reflect_the_ambient_light() {
    let mut assets = TestAssets::new();
    let gold = [255, 200, 80, 255];
    assets.write("gold.png", 4, 4, gold);
    let materials = [
        ("rough plastic", rgb(DEFAULT_ORM)),
        ("rough metal", [255, 255, 255]),
        ("polished metal", [255, 0, 255]),
    ];
    for (i, (_, orm)) in materials.iter().enumerate() {
        assets.write(&format!("orm_{i}.png"), 4, 4, [orm[0], orm[1], orm[2], 255]);
    }
    let gold_image = assets.load("gold.png");
    // A blue sky over a dark ground: an upright mirror facing the camera sees the sky.
    let ambient = AmbientLight::new([120, 170, 255], [40, 30, 20], 1.0);
    let normal = decode(normal_map_texel(Vec3::Z));
    let mut shown = Vec::new();
    for (i, (what, orm)) in materials.into_iter().enumerate() {
        let orm_map = assets.load(&format!("orm_{i}.png"));
        let sprite = Sprite::new(gold_image, WorldPos::ZERO).with_orm_map(orm_map);
        let pixel = draw_lit(&assets, Some(ambient), [sprite]).at(32, 16);
        assert_close(
            pixel,
            tonemapped(lit(rgb(gold), normal, orm, &ambient)),
            what,
        );
        shown.push(pixel);
    }
    let [plastic, rough_metal, polished_metal] = [shown[0], shown[1], shown[2]];
    // The metals are not black, with no diffuse light: they reflect the ambient light, tinted
    // by their colour.
    for metal in [rough_metal, polished_metal] {
        assert!(metal[0] > 50 && metal[0] > metal[2], "{shown:?}");
    }
    // The polished metal reflects the blue sky alone, the rough one the dark ground too.
    assert!(polished_metal[2] > rough_metal[2], "{shown:?}");
    assert_ne!(plastic, rough_metal);
}

#[test]
fn ambient_occlusion_darkens_the_ambient_light() {
    let mut assets = TestAssets::new();
    assets.write("grey.png", 4, 4, GREY);
    let half_occluded = [128, 255, 0, 255];
    assets.write("occluded.png", 4, 4, half_occluded);
    let grey = assets.load("grey.png");
    let occluded = assets.load("occluded.png");
    let sprite = Sprite::new(grey, WorldPos::ZERO).with_orm_map(occluded);
    let pixel = draw_lit(&assets, None, [sprite]).at(32, 16);
    let normal = decode(normal_map_texel(Vec3::Z));
    let expected = lit(
        rgb(GREY),
        normal,
        rgb(half_occluded),
        &AmbientLight::default(),
    );
    assert_close(pixel, tonemapped(expected), "half occluded");
    assert!(pixel[0] < tonemapped(lit_by_default(rgb(GREY)))[0]);
}

#[test]
fn semi_transparent_pixels_are_lit_as_the_opaque_ones() {
    let mut assets = TestAssets::new();
    let gold = [255, 200, 80];
    let alpha = 128;
    // The two columns on the left are opaque, the two on the right semi-transparent.
    let row = [
        [[gold[0], gold[1], gold[2], 255]; 2],
        [[gold[0], gold[1], gold[2], alpha]; 2],
    ]
    .concat();
    assets.write_pixels("gold.png", 4, 4, &row.repeat(4).concat());
    let tilted = Vec3::new(0.4, -0.3, 1.0);
    assets.write("normal.png", 4, 4, normal_map_texel(tilted));
    let orm = [230, 90, 200];
    assets.write("orm.png", 4, 4, [orm[0], orm[1], orm[2], 255]);
    let image = assets.load("gold.png");
    let normal_map = assets.load("normal.png");
    let orm_map = assets.load("orm.png");

    let ambient = AmbientLight::new([120, 170, 255], [90, 60, 30], 1.5);
    let sprite = Sprite::new(image, WorldPos::ZERO)
        .with_normal_map(normal_map)
        .with_orm_map(orm_map);
    let pixels = draw_lit(&assets, Some(ambient), [sprite]);
    let light = lit(gold, decode(normal_map_texel(tilted)), orm, &ambient);
    assert_close(pixels.at(31, 16), tonemapped(light), "opaque");
    // Blended over the black background by its opacity, in HDR, before the tonemapping.
    let blended = scaled(light, f64::from(alpha) / 255.0);
    assert_close(pixels.at(32, 16), tonemapped(blended), "semi-transparent");
}

#[test]
fn sprite_whose_normal_map_or_orm_map_is_not_the_size_of_its_image_is_not_drawn() {
    let mut assets = TestAssets::new();
    assets.write("grey.png", 4, 4, GREY);
    assets.write("small.png", 2, 2, DEFAULT_ORM);
    let grey = assets.load("grey.png");
    let small = assets.load("small.png");
    let bare = Sprite::new(grey, WorldPos::ZERO);
    for sprite in [bare.with_normal_map(small), bare.with_orm_map(small)] {
        let pixels = draw_lit(&assets, None, [sprite]);
        assert_eq!(pixels.at(32, 16), BACKGROUND, "{sprite:?}");
    }
}

#[test]
fn reloaded_maps_are_drawn_in_their_new_version() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    assets.write("grey.png", 4, 4, GREY);
    let up = world_up(&config().projection);
    assets.write("normal.png", 4, 4, normal_map_texel(up));
    assets.write("orm.png", 4, 4, DEFAULT_ORM);
    let grey = assets.load("grey.png");
    let normal = assets.load("normal.png");
    let orm = assets.load("orm.png");
    let mut frame = gpu.frame(config());
    let mut world = world(WorldPos::ZERO);
    world.insert_resource(RED_SKY_BLUE_GROUND);
    world.spawn(
        Sprite::new(grey, WorldPos::ZERO)
            .with_normal_map(normal)
            .with_orm_map(orm),
    );
    let facing_up = gpu
        .draw(&mut frame, &mut world, &assets.assets, REFERENCE)
        .at(32, 16);

    assets.write("normal.png", 4, 4, normal_map_texel(-up));
    assets.wait_image(normal, normal_map_texel(-up));
    let facing_down = gpu
        .draw(&mut frame, &mut world, &assets.assets, REFERENCE)
        .at(32, 16);
    assert!(
        facing_up[0] > facing_up[2] && facing_down[2] > facing_down[0],
        "{facing_up:?} {facing_down:?}"
    );

    assets.write("orm.png", 4, 4, [0, 255, 0, 255]);
    assets.wait_image(orm, [0, 255, 0, 255]);
    let occluded = gpu
        .draw(&mut frame, &mut world, &assets.assets, REFERENCE)
        .at(32, 16);
    assert_eq!(occluded, BACKGROUND);
}
