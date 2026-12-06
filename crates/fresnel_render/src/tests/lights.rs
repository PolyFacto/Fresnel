//! Tests that draw sprites lit by dynamic lights and read the pixels back, on the software
//! adapter of the system. The pixels of a floor are compared with the BRDF of `pbr.wgsl` and the
//! lights of `lights.wgsl`, written again below.

use fresnel_math::{ScreenPos, Vec3};

use super::lighting::{
    DIELECTRIC_REFLECTANCE, GREY, MIN_FACING, Triple, decode, dot, rgb, scaled, to_triple,
};
use super::*;
use crate::lights::world_to_camera;
use crate::material::world_up;
use crate::view::size_to_vec2;
use crate::{AmbientLight, DEFAULT_ORM, Light, LightKind, normal_map_texel};

/// No ambient light: only the dynamic lights show.
const DARK: AmbientLight = AmbientLight {
    sky: [255; 3],
    ground: [255; 3],
    intensity: 0.0,
};

/// The smallest roughness, `MIN_ROUGHNESS` in `pbr.wgsl`.
const MIN_ROUGHNESS: f64 = 0.045;
/// The distance below which a light no longer grows brighter, `MIN_LIGHT_DISTANCE` in
/// `lights.wgsl`.
const MIN_LIGHT_DISTANCE: f64 = 0.25;

/// A warm light.
const TORCH: [u8; 3] = [255, 180, 110];

fn sub(a: Triple, b: Triple) -> Triple {
    [0, 1, 2].map(|i| a[i] - b[i])
}

fn length(a: Triple) -> f64 {
    dot(a, a).sqrt()
}

/// `direction`, a direction of the world, in the space of the camera of the tests, of length 1.
fn in_camera_space(direction: Triple) -> Triple {
    let to_camera = world_to_camera(&config().projection);
    let turned = to_triple(
        to_camera
            * Vec3::from_array(direction.map(|v| {
                #[expect(
                    clippy::cast_possible_truncation,
                    reason = "the directions of the tests are small"
                )]
                let v = v as f32;
                v
            })),
    );
    scaled(turned, 1.0 / length(turned))
}

/// The light a pixel of the sRGB colour `albedo`, of `normal` and of the ORM texel `orm` sends
/// towards the camera, lit from `to_light` by a light of `radiance`, as `direct_light` in
/// `pbr.wgsl`.
fn direct(
    albedo: [u8; 3],
    normal: Triple,
    orm: [u8; 3],
    to_light: Triple,
    radiance: Triple,
) -> Triple {
    let lit = dot(normal, to_light);
    if lit <= 0.0 {
        return [0.0; 3];
    }
    let albedo = albedo.map(srgb_to_linear);
    let [_, roughness, metallic] = orm.map(|value| f64::from(value) / 255.0);
    let roughness = roughness.max(MIN_ROUGHNESS);
    let camera = [0.0, 0.0, 1.0];
    let facing = normal[2].max(MIN_FACING);
    let sum = [0, 1, 2].map(|i| to_light[i] + camera[i]);
    let half = scaled(sum, 1.0 / length(sum));
    let normal_half = dot(normal, half).max(0.0);
    let camera_half = half[2].max(0.0);
    let alpha2 = roughness.powi(4);
    let spread = normal_half * normal_half * (alpha2 - 1.0) + 1.0;
    let distribution = alpha2 / (std::f64::consts::PI * spread * spread);
    let visibility = 0.5
        / (lit * (facing * facing * (1.0 - alpha2) + alpha2).sqrt()
            + facing * (lit * lit * (1.0 - alpha2) + alpha2).sqrt());
    [0, 1, 2].map(|i| {
        let reflectance = DIELECTRIC_REFLECTANCE + (albedo[i] - DIELECTRIC_REFLECTANCE) * metallic;
        let fresnel = reflectance + (1.0 - reflectance) * (1.0 - camera_half).powi(5);
        let specular = fresnel * distribution * visibility;
        let diffuse = (1.0 - fresnel) * (1.0 - metallic) * albedo[i] / std::f64::consts::PI;
        (diffuse + specular) * radiance[i] * std::f64::consts::PI * lit
    })
}

/// The linear colour of `light` times its intensity.
fn radiance(light: &Light) -> Triple {
    light
        .color
        .map(|channel| srgb_to_linear(channel) * f64::from(light.intensity))
}

/// The light a point `point` of the world, of `albedo`, `normal`, in the space of the camera,
/// and `orm`, sends towards the camera, lit by `light`, as `dynamic_light` in `lights.wgsl`.
fn lit_by(albedo: [u8; 3], normal: Triple, orm: [u8; 3], point: Triple, light: &Light) -> Triple {
    let (reach, axis, angles) = match light.kind {
        LightKind::Directional { direction } => {
            let to_light = in_camera_space(scaled(to_triple(direction), -1.0));
            return direct(albedo, normal, orm, to_light, radiance(light));
        }
        LightKind::Point { reach } => (reach, None, None),
        LightKind::Spot {
            reach,
            direction,
            inner_angle,
            outer_angle,
        } => (
            reach,
            Some(to_triple(direction)),
            Some((inner_angle, outer_angle)),
        ),
    };
    let to_light = sub(to_triple(light.source().0), point);
    let distance = length(to_light);
    let reach = f64::from(reach);
    if distance >= reach {
        return [0.0; 3];
    }
    let window = (1.0 - (distance / reach).powi(4)).clamp(0.0, 1.0);
    let mut weight = window * window / distance.max(MIN_LIGHT_DISTANCE).powi(2);
    if let (Some(axis), Some((inner, outer))) = (axis, angles) {
        let from_light = scaled(to_light, -1.0 / distance);
        let cosine = dot(scaled(axis, 1.0 / length(axis)), from_light);
        let [cos_inner, cos_outer] =
            [inner, outer].map(|angle| f64::from(angle).to_radians().cos());
        let cone = ((cosine - cos_outer) / (cos_inner - cos_outer)).clamp(0.0, 1.0);
        weight *= cone * cone;
    }
    let direction = in_camera_space(scaled(to_light, 1.0 / distance));
    direct(
        albedo,
        normal,
        orm,
        direction,
        scaled(radiance(light), weight),
    )
}

/// The point of the ground at height 0 the centre of the target pixel `(x, y)` shows, through
/// the camera at the origin, at the reference resolution.
fn ground_under(x: u32, y: u32) -> Triple {
    let screen = size_to_vec2((x, y)) + 0.5 - size_to_vec2(REFERENCE) / 2.0;
    to_triple(config().projection.to_world(ScreenPos(screen), 0.0).0)
}

/// The colour shown for a pixel of a grey floor of `orm` at `(x, y)` lit by `lights` alone.
fn floor_pixel(x: u32, y: u32, orm: [u8; 3], lights: &[Light]) -> [u8; 4] {
    let normal = decode(normal_map_texel(world_up(&config().projection)));
    let point = ground_under(x, y);
    let light = lights.iter().fold([0.0; 3], |sum, light| {
        let lit = lit_by(rgb(GREY), normal, orm, point, light);
        [0, 1, 2].map(|i| sum[i] + lit[i])
    });
    tonemapped(light)
}

/// A grey floor that covers the target, through a camera at the origin.
fn floor(assets: &mut TestAssets, orm: Option<[u8; 3]>) -> Sprite {
    let (width, height) = REFERENCE;
    assets.write("floor.png", width, height, GREY);
    let image = assets.load("floor.png");
    let floor = Sprite::new(image, WorldPos::ZERO).with_orientation(Orientation::Flat);
    match orm {
        Some([o, r, m]) => {
            assets.write("orm.png", width, height, [o, r, m, 255]);
            floor.with_orm_map(assets.load("orm.png"))
        }
        None => floor,
    }
}

/// Draws `sprites` and `lights` without an ambient light, through a camera at the origin.
fn draw_in_the_dark(
    assets: &TestAssets,
    sprites: &[Sprite],
    lights: &[Light],
) -> crate::test_support::Pixels {
    let gpu = Gpu::shared();
    let mut frame = gpu.frame(config());
    let mut world = world(WorldPos::ZERO);
    world.insert_resource(DARK);
    for &sprite in sprites {
        world.spawn(sprite);
    }
    for &light in lights {
        world.spawn(light);
    }
    gpu.draw(&mut frame, &mut world, &assets.assets, REFERENCE)
        .exact()
}

/// Checks the pixels of the rows `rows` of `pixels`, a floor of `orm` lit by `lights`, against
/// the model.
fn assert_floor(pixels: &crate::test_support::Pixels, orm: [u8; 3], lights: &[Light]) {
    let (width, height) = REFERENCE;
    for y in (1..height).step_by(5) {
        for x in (0..width).step_by(3) {
            assert_close(
                pixels.at(x, y),
                floor_pixel(x, y, orm, lights),
                &format!("pixel ({x}, {y})"),
            );
        }
    }
}

#[test]
fn a_point_light_lights_the_floor_around_it_and_fades_out_at_its_reach() {
    let mut assets = TestAssets::new();
    let floor = floor(&mut assets, None);
    let torch = Light::point(TORCH, 1.5, 2.5).with_position(WorldPos::new(0.0, 0.0, 1.0));
    let pixels = draw_in_the_dark(&assets, &[floor], &[torch]);
    assert_floor(&pixels, rgb(DEFAULT_ORM), &[torch]);
    // Under the light, the floor is lit; at the left and right edges, beyond its reach, dark.
    assert!(pixels.at(32, 16)[0] > 100, "{:?}", pixels.at(32, 16));
    assert_eq!(pixels.at(0, 16), BACKGROUND);
    assert_eq!(pixels.at(63, 16), BACKGROUND);
    // Brighter nearer the light.
    let row = pixels.row(16, 32..60);
    assert!(
        row.windows(2).all(|pair| pair[0][0] >= pair[1][0]),
        "{row:?}"
    );
}

#[test]
fn a_spot_lights_the_floor_inside_its_cone() {
    let mut assets = TestAssets::new();
    let floor = floor(&mut assets, Some([255, 120, 0]));
    let lantern = Light::spot(TORCH, 4.0, 4.0, Vec3::new(0.3, 0.0, -1.0), 15.0, 30.0)
        .with_position(WorldPos::new(0.0, 0.0, 2.0));
    let pixels = draw_in_the_dark(&assets, &[floor], &[lantern]);
    assert_floor(&pixels, [255, 120, 0], &[lantern]);
    // The axis meets the floor at (0.6, 0, 0), to the right of the centre and lower: lit. The
    // top left corner is far out of the cone.
    assert!(pixels.at(36, 18)[0] > 100, "{:?}", pixels.at(36, 18));
    assert_eq!(pixels.at(10, 4), BACKGROUND);
}

#[test]
fn a_directional_light_lights_everything_alike() {
    let mut assets = TestAssets::new();
    let floor = floor(&mut assets, None);
    let sun = Light::directional([255, 240, 220], 0.8, Vec3::new(1.0, 0.5, -1.0));
    let pixels = draw_in_the_dark(&assets, &[floor], &[sun]);
    assert_floor(&pixels, rgb(DEFAULT_ORM), &[sun]);
    assert_eq!(pixels.at(0, 0), pixels.at(63, 31));
    // A directional light shines from far away: its position does not matter.
    let moved = sun.with_position(WorldPos::new(100.0, -50.0, 3.0));
    let moved_pixels = draw_in_the_dark(&assets, &[floor], &[moved]);
    assert_eq!(moved_pixels.at(10, 10), pixels.at(10, 10));
}

#[test]
fn lights_add_up() {
    let mut assets = TestAssets::new();
    let floor = floor(&mut assets, None);
    let lights = [
        Light::point([255, 60, 60], 1.0, 3.0).with_position(WorldPos::new(-1.0, 0.0, 0.5)),
        Light::point([60, 60, 255], 1.0, 3.0).with_position(WorldPos::new(1.0, 0.0, 0.5)),
        Light::directional([255; 3], 0.1, Vec3::NEG_Z),
    ];
    let pixels = draw_in_the_dark(&assets, &[floor], &lights);
    assert_floor(&pixels, rgb(DEFAULT_ORM), &lights);
}

#[test]
fn the_offset_moves_the_point_a_light_shines_from() {
    let mut assets = TestAssets::new();
    let floor = floor(&mut assets, None);
    let raised = Light::point(TORCH, 1.0, 3.0).with_position(WorldPos::new(0.5, 0.0, 1.0));
    let offset = Light::point(TORCH, 1.0, 3.0)
        .with_position(WorldPos::new(0.0, 0.0, 0.0))
        .with_offset(Vec3::new(0.5, 0.0, 1.0));
    let raised = draw_in_the_dark(&assets, &[floor], &[raised]);
    let offset = draw_in_the_dark(&assets, &[floor], &[offset]);
    for y in [4, 16, 28] {
        assert_eq!(raised.row(y, 0..64), offset.row(y, 0..64), "row {y}");
    }
}

#[test]
fn ambient_occlusion_does_not_darken_the_dynamic_lights() {
    let mut assets = TestAssets::new();
    let occluded = floor(&mut assets, Some([0, 255, 0]));
    let torch = Light::point(TORCH, 1.5, 3.0).with_position(WorldPos::new(0.0, 0.0, 1.0));
    let mut bare_assets = TestAssets::new();
    let bare = self::floor(&mut bare_assets, None);
    let occluded = draw_in_the_dark(&assets, &[occluded], &[torch]);
    let bare = draw_in_the_dark(&bare_assets, &[bare], &[torch]);
    assert_eq!(occluded.row(16, 0..64), bare.row(16, 0..64));
}

#[test]
fn semi_transparent_pixels_are_lit_by_the_lights_as_the_opaque_ones() {
    let mut assets = TestAssets::new();
    let alpha = 128;
    let [r, g, b, _] = GREY;
    // The left half of the floor is opaque, the right half semi-transparent.
    let (width, height) = REFERENCE;
    let row = [
        vec![GREY; (width / 2) as usize],
        vec![[r, g, b, alpha]; (width / 2) as usize],
    ]
    .concat();
    assets.write_pixels(
        "floor.png",
        width,
        height,
        &row.repeat(height as usize).concat(),
    );
    let image = assets.load("floor.png");
    let floor = Sprite::new(image, WorldPos::ZERO).with_orientation(Orientation::Flat);
    let torch = Light::point(TORCH, 2.0, 3.0).with_position(WorldPos::new(0.0, 0.0, 1.0));
    let pixels = draw_in_the_dark(&assets, &[floor], &[torch]);
    let normal = decode(normal_map_texel(world_up(&config().projection)));
    for x in [26, 30, 34, 38] {
        let light = lit_by(
            rgb(GREY),
            normal,
            rgb(DEFAULT_ORM),
            ground_under(x, 16),
            &torch,
        );
        let expected = if x < width / 2 {
            light
        } else {
            // Blended over the black background by its opacity, in HDR.
            scaled(light, f64::from(alpha) / 255.0)
        };
        assert_close(
            pixels.at(x, 16),
            tonemapped(expected),
            &format!("pixel {x}"),
        );
    }
}

#[test]
fn an_upright_sprite_is_lit_from_in_front_and_not_from_behind() {
    let mut assets = TestAssets::new();
    assets.write("grey.png", 8, 8, GREY);
    let grey = assets.load("grey.png");
    let wall = Sprite::new(grey, WorldPos::ZERO);
    // `x + y` grows towards the camera.
    let front = Light::point(TORCH, 2.0, 4.0).with_position(WorldPos::new(1.0, 1.0, 0.0));
    let behind = Light::point(TORCH, 2.0, 4.0).with_position(WorldPos::new(-1.0, -1.0, 0.0));
    let lit = draw_in_the_dark(&assets, &[wall], &[front]);
    let unlit = draw_in_the_dark(&assets, &[wall], &[behind]);
    assert!(lit.at(32, 16)[0] > 50, "{:?}", lit.at(32, 16));
    assert_eq!(unlit.at(32, 16), BACKGROUND);
}

#[test]
fn a_light_out_of_the_screen_lights_it_through_the_index() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    let floor = floor(&mut assets, None);
    // Projects to (0, 40), below the screen, which shows the rows -16 to 16 around the camera.
    let below = Light::point(TORCH, 3.0, 4.0).with_position(WorldPos::new(2.5, 2.5, 0.5));
    let mut frame = gpu.frame(config());
    let mut world = world(WorldPos::ZERO);
    world.insert_resource(DARK);
    world.spawn((Position::new(WorldPos::ZERO), floor));
    world.spawn((Position::new(below.position), below));
    let scanned = gpu.draw(&mut frame, &mut world, &assets.assets, REFERENCE);
    index_positions(&mut world);
    let indexed = gpu.draw(&mut frame, &mut world, &assets.assets, REFERENCE);
    assert!(indexed.at(32, 31)[0] > 50, "{:?}", indexed.at(32, 31));
    for y in [0, 16, 31] {
        assert_eq!(indexed.row(y, 0..64), scanned.row(y, 0..64), "row {y}");
    }
    assert_floor(&indexed.exact(), rgb(DEFAULT_ORM), &[below]);
}
