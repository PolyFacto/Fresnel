//! Draws an isometric floor of tiles and a character walking around it, through a camera, and
//! the outline of the floor over them.
//!
//! Checks the renderer by hand on a real display: run it with
//! `cargo run -p fresnel_render --example sprites`, as described in
//! `docs/engine/procedures/render.md`, then:
//!
//! - the floor never hides the character, which stands on it, wherever it walks;
//! - the yellow outline of the floor is drawn over the tiles and over the character, and grows
//!   thicker with the window, as the sprites grow larger;
//! - resize the window: the reference resolution stays fitted, and the other dimension shows
//!   more of the floor;
//! - edit `tile.png` or `character.png`, in the folder the example prints: the sprites are drawn
//!   in their new version;
//! - the orb above the centre of the floor, an additive particle brighter than white, glows: the
//!   bloom spreads its light around it;
//! - the scene is lit at night, by a dim blue ambient light and three dynamic lights: a torch the
//!   character carries above its head, which lights the floor around it as it walks, the orb,
//!   which flickers, and a cold spot from the top corner, whose cone draws an ellipse on the
//!   floor;
//! - `1`, `2`, `3` and `4` turn the post-processing effects of the global volume on and off, all
//!   on at the start: the exposure, half a stop brighter, the bloom, the colour grading, warmer
//!   and more contrasted, and the vignette, which darkens the corners. The outline keeps its
//!   colour whatever they do;
//! - the camera glides slowly from side to side: at its right end, a local volume over the
//!   floor makes the frame darker, colder and greyer, fading in and out smoothly as the camera
//!   comes and goes;
//! - `5` turns the dynamic lights off and on;
//! - `Escape` or the close button quits.
//!
//! The images are drawn by the example itself, into the `fresnel_render_example` folder of the
//! temporary folder of the system, along with the log file.

use std::f32::consts::TAU;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use fresnel_assets::{AssetConfig, Assets, Handle, Image};
use fresnel_ecs::{Entity, World};
use fresnel_jobs::{JobConfig, JobSystem};
use fresnel_math::{IsoProjection, Vec2, Vec3, WorldPos};
use fresnel_platform::{Event, Key, Platform, WindowConfig};
use fresnel_render::{
    AmbientLight, Blend, Bloom, Camera, ColorGrading, ColorGradingOverrides, Exposure,
    ExposureOverrides, Light, Line, Orientation, Particle, ParticleGroup, Particles, Placement,
    PostProcess, PostProcessVolume, RenderConfig, Renderer, Sprite, Vignette, VolumeShape,
};
use fresnel_spatial::Position;

// The sizes are `u16` and `i16`, which convert to `f32` exactly.
const WINDOW_WIDTH: u32 = 1280;
const WINDOW_HEIGHT: u32 = 720;

/// Tiles of 128×64 reference pixels, and 64 pixels per unit of height.
const TILE_WIDTH_PX: u16 = 128;
const TILE_HEIGHT_PX: u16 = 64;
const HEIGHT_PX_PER_UNIT: f32 = 64.0;
/// The floor covers this many tiles along `x` and along `y`.
const FLOOR_TILES: i16 = 12;

const CHARACTER_WIDTH_PX: u16 = 48;
const CHARACTER_HEIGHT_PX: u16 = 96;
/// The radius of the circle the character walks, in tiles.
const WALK_RADIUS_TILES: f32 = 4.0;
/// The time the character takes to walk the circle once.
const WALK_PERIOD_S: f32 = 8.0;

/// sRGB colours of the images: red, green, blue and alpha.
const TILE_COLOR: [u8; 4] = [86, 140, 74, 255];
const TILE_EDGE_COLOR: [u8; 4] = [58, 99, 50, 255];
const CHARACTER_COLOR: [u8; 4] = [201, 72, 58, 255];
const CLEAR_COLOR: [u8; 3] = [24, 28, 36];
const OUTLINE_COLOR: [u8; 4] = [240, 200, 60, 255];
const TRANSPARENT: [u8; 4] = [0, 0, 0, 0];
/// How far from the edge of a tile its darker border goes, as a fraction of the half diagonal.
const TILE_EDGE: f32 = 0.92;

/// The size of the image of the orb, and of the orb on the screen, in pixels.
const ORB_IMAGE_PX: u16 = 32;
const ORB_SIZE_PX: f32 = 40.0;
/// The height of the orb above the centre of the floor.
const ORB_HEIGHT: f32 = 1.5;
/// The colour of the orb, in linear values: far brighter than white, so that it blooms.
const ORB_COLOR: [f32; 4] = [6.0, 4.0, 1.5, 1.0];

/// How far the camera glides to each side of the centre of the floor, along the width of the
/// screen, in tiles along `x` and along `y`.
const CAMERA_GLIDE_TILES: f32 = 3.0;
/// The time the camera takes to glide to each side and back.
const CAMERA_GLIDE_PERIOD_S: f32 = 16.0;
/// The local volume at the right end of the glide of the camera: a circle, which fades out
/// beyond it, darker, colder and greyer than the rest of the floor.
const COLD_RADIUS_TILES: f32 = 1.0;
const COLD_BLEND_TILES: f32 = 3.0;
/// Half a stop darker than the global volume, so that the frame changes gently.
const COLD_EV: f32 = 0.0;
const COLD_TEMPERATURE: f32 = -0.4;
const COLD_SATURATION: f32 = -0.3;

/// The keys that turn the effects on and off, in the order of [`Effects`].
const EFFECT_KEYS: [Key; 4] = [Key::Digit1, Key::Digit2, Key::Digit3, Key::Digit4];
/// The key that turns the dynamic lights off and on.
const LIGHTS_KEY: Key = Key::Digit5;

/// The night: a dim blue sky over a dark ground.
const NIGHT: AmbientLight = AmbientLight {
    sky: [90, 110, 170],
    ground: [40, 36, 32],
    intensity: 0.3,
};
/// The torch the character carries, above its head.
const TORCH_COLOR: [u8; 3] = [255, 170, 90];
const TORCH_INTENSITY: f32 = 3.0;
const TORCH_REACH_TILES: f32 = 5.0;
const TORCH_OFFSET: Vec3 = Vec3::new(0.0, 0.0, 1.8);
/// The light of the orb, which flickers gently, as a calm flame, by up to 8% of its intensity.
const ORB_LIGHT_COLOR: [u8; 3] = [255, 200, 120];
const ORB_INTENSITY: f32 = 2.0;
const ORB_FLICKER: f32 = 0.08;
const ORB_FLICKER_HZ: [f32; 2] = [2.0, 3.1];
const ORB_REACH_TILES: f32 = 6.0;
/// The spot from the top corner of the floor, high above it, aimed at its centre.
const SPOT_COLOR: [u8; 3] = [170, 200, 255];
const SPOT_INTENSITY: f32 = 12.0;
const SPOT_REACH_TILES: f32 = 14.0;
const SPOT_HEIGHT: f32 = 4.0;
const SPOT_ANGLES_DEG: [f32; 2] = [12.0, 22.0];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let folder = std::env::temp_dir().join("fresnel_render_example");
    std::fs::create_dir_all(&folder)?;
    let mut log = fresnel_log::Config::new(&folder, "sprites", env!("CARGO_PKG_VERSION"));
    // The debug messages of wgpu would hide those of the example.
    log.max_level = fresnel_log::LevelFilter::Info;
    fresnel_log::init(log)?;
    write_tile(&folder.join("tile.png"))?;
    write_character(&folder.join("character.png"))?;
    write_orb(&folder.join("orb.png"))?;
    println!(
        "images in {}: edit them to see them reload",
        folder.display()
    );
    println!("1: exposure, 2: bloom, 3: colour grading, 4: vignette");

    let mut platform = Platform::new()?;
    let window = platform.create_window(&WindowConfig::new(
        "fresnel_render",
        WINDOW_WIDTH,
        WINDOW_HEIGHT,
    ))?;
    let projection = IsoProjection::new(size(TILE_WIDTH_PX, TILE_HEIGHT_PX), HEIGHT_PX_PER_UNIT);
    let mut renderer = Renderer::new(
        &window,
        RenderConfig {
            clear_color: CLEAR_COLOR,
            ..RenderConfig::new(projection)
        },
    )?;

    let jobs = Arc::new(JobSystem::new(JobConfig::default())?);
    let mut assets = Assets::new(jobs, AssetConfig::new(&folder))?;
    let tile = assets.load::<Image>("tile.png");
    let character_image = assets.load::<Image>("character.png");
    let orb = assets.load::<Image>("orb.png");

    let mut world = World::new();
    let centre = f32::midpoint(0.0, f32::from(FLOOR_TILES));
    let camera = world.spawn(Camera::new(WorldPos::new(centre, centre, 0.0)));
    for x in 0..FLOOR_TILES {
        for y in 0..FLOOR_TILES {
            world.spawn(
                Sprite::new(tile, Placement::grid(i32::from(x), i32::from(y), 0))
                    .with_orientation(Orientation::Flat),
            );
        }
    }
    // The tiles lie on the ground, centred on their tile; the character stands on its feet, the
    // lowest point of its image.
    let character = world.spawn(
        Sprite::new(character_image, WorldPos::new(centre, centre, 0.0))
            .with_anchor(Vec2::new(0.5, 1.0)),
    );

    let orb_position = WorldPos::new(centre, centre, ORB_HEIGHT);
    world.insert_resource(orb_particles(orb, orb_position));
    let mut effects = [true; 4];
    let global = world.spawn(PostProcessVolume::global(post_process(effects)));
    world.spawn(cold_volume(centre));

    world.insert_resource(NIGHT);
    let mut lights = SceneLights::spawn(&mut world, centre, orb_position);

    let outline = floor_outline();
    let start = Instant::now();
    let mut events = Vec::new();
    loop {
        platform.poll_events(&mut events);
        for event in &events {
            match *event {
                Event::Quit
                | Event::CloseRequested { .. }
                | Event::KeyPressed {
                    key: Key::Escape, ..
                } => return Ok(()),
                Event::KeyPressed { key, repeat: false } => {
                    if let Some(effect) = EFFECT_KEYS.iter().position(|&k| k == key) {
                        effects[effect] = !effects[effect];
                        if let Some(volume) = world.get_mut::<PostProcessVolume>(global) {
                            *volume = PostProcessVolume::global(post_process(effects));
                        }
                    } else if key == LIGHTS_KEY {
                        lights.on = !lights.on;
                    }
                }
                _ => {}
            }
        }
        assets.update();

        let elapsed_s = start.elapsed().as_secs_f32();
        let angle = elapsed_s / WALK_PERIOD_S * TAU;
        let position = WorldPos::new(
            centre + WALK_RADIUS_TILES * angle.cos(),
            centre + WALK_RADIUS_TILES * angle.sin(),
            0.0,
        );
        if let Some(sprite) = world.get_mut::<Sprite>(character) {
            sprite.placement = Placement::Free(position);
        }
        lights.update(&mut world, elapsed_s, position);
        let glide = CAMERA_GLIDE_TILES * (elapsed_s / CAMERA_GLIDE_PERIOD_S * TAU).sin();
        if let Some(camera) = world.get_mut::<Camera>(camera) {
            // Along `x` and against `y`: straight across the screen.
            camera.position = WorldPos::new(centre + glide, centre - glide, 0.0);
        }
        renderer.render(&mut world, &assets, &outline);
    }
}

/// The orb of `image` at `position`: one particle, added to what is behind it.
fn orb_particles(image: Handle<Image>, position: WorldPos) -> Particles {
    let mut particles = Particles::new();
    let group = ParticleGroup {
        image,
        region: None,
        blend: Blend::Additive,
        position,
    };
    particles.push_group(group, 1)[0] = Particle {
        position,
        size: ORB_SIZE_PX,
        rotation: 0.0,
        color: ORB_COLOR,
    };
    particles
}

/// The dynamic lights of the example.
struct SceneLights {
    torch: Entity,
    orb: Entity,
    spot: Entity,
    /// Whether they shine.
    on: bool,
}

impl SceneLights {
    /// Spawns the torch, the light of the orb at `orb_position`, and the spot aimed at the
    /// centre of the floor, `centre` along `x` and `y`.
    fn spawn(world: &mut World, centre: f32, orb_position: WorldPos) -> Self {
        let torch = world.spawn(
            Light::point(TORCH_COLOR, TORCH_INTENSITY, TORCH_REACH_TILES).with_offset(TORCH_OFFSET),
        );
        let orb = world.spawn(
            Light::point(ORB_LIGHT_COLOR, ORB_INTENSITY, ORB_REACH_TILES)
                .with_position(orb_position),
        );
        let spot_position = WorldPos::new(0.0, 0.0, SPOT_HEIGHT);
        let [inner, outer] = SPOT_ANGLES_DEG;
        let aim = WorldPos::new(centre, centre, 0.0).0 - spot_position.0;
        let spot = world.spawn(
            Light::spot(
                SPOT_COLOR,
                SPOT_INTENSITY,
                SPOT_REACH_TILES,
                aim,
                inner,
                outer,
            )
            .with_position(spot_position),
        );
        Self {
            torch,
            orb,
            spot,
            on: true,
        }
    }

    /// Moves the torch to the character, at `character`, and flickers the orb, `elapsed_s`
    /// seconds after the start, or turns every light off.
    fn update(&self, world: &mut World, elapsed_s: f32, character: WorldPos) {
        // Two waves of unrelated frequencies, which never repeat the same flicker.
        let [slow, fast] = ORB_FLICKER_HZ.map(|hz| (elapsed_s * hz * TAU).sin());
        let flicker = 1.0 + ORB_FLICKER * f32::midpoint(slow, fast);
        let on = if self.on { 1.0 } else { 0.0 };
        for (entity, intensity) in [
            (self.torch, TORCH_INTENSITY),
            (self.orb, ORB_INTENSITY * flicker),
            (self.spot, SPOT_INTENSITY),
        ] {
            if let Some(light) = world.get_mut::<Light>(entity) {
                light.intensity = intensity * on;
            }
        }
        if let Some(torch) = world.get_mut::<Light>(self.torch) {
            torch.position = character;
        }
    }
}

/// The local volume at the right end of the glide of the camera, the centre of the floor being
/// `centre` along `x` and `y`: darker, colder and greyer, above the global volume.
fn cold_volume(centre: f32) -> (Position, PostProcessVolume) {
    let position = WorldPos::new(
        centre + CAMERA_GLIDE_TILES,
        centre - CAMERA_GLIDE_TILES,
        0.0,
    );
    let volume = PostProcessVolume {
        shape: VolumeShape::Circle {
            radius: COLD_RADIUS_TILES,
        },
        priority: 1.0,
        blend_distance: COLD_BLEND_TILES,
        exposure: ExposureOverrides { ev: Some(COLD_EV) },
        color_grading: ColorGradingOverrides {
            temperature: Some(COLD_TEMPERATURE),
            saturation: Some(COLD_SATURATION),
            ..ColorGradingOverrides::default()
        },
        ..PostProcessVolume::default()
    };
    (Position::new(position), volume)
}

/// The post-processing of the example, with the exposure, the bloom, the colour grading and the
/// vignette turned on as `effects` says, in this order.
fn post_process([exposure, bloom, grading, vignette]: [bool; 4]) -> PostProcess {
    let mut post = PostProcess::default();
    if exposure {
        post.exposure = Exposure { ev: 0.5 };
    }
    if bloom {
        post.bloom = Bloom {
            intensity: 0.8,
            ..Bloom::default()
        };
    }
    if grading {
        post.color_grading = ColorGrading {
            temperature: 0.3,
            contrast: 0.15,
            saturation: 0.1,
            ..ColorGrading::default()
        };
    }
    if vignette {
        post.vignette = Vignette {
            intensity: 0.35,
            ..Vignette::default()
        };
    }
    post
}

/// The lines around the floor, on the ground.
fn floor_outline() -> [Line; 4] {
    let side = f32::from(FLOOR_TILES);
    let corners = [
        WorldPos::ZERO,
        WorldPos::new(side, 0.0, 0.0),
        WorldPos::new(side, side, 0.0),
        WorldPos::new(0.0, side, 0.0),
    ];
    std::array::from_fn(|index| {
        let next = corners[(index + 1) % corners.len()];
        Line::new(corners[index], next, OUTLINE_COLOR)
    })
}

/// Draws a tile: a diamond as wide and as high as a tile, with a darker border.
fn write_tile(path: &Path) -> std::io::Result<()> {
    let half = size(TILE_WIDTH_PX, TILE_HEIGHT_PX) / 2.0;
    write_image(path, TILE_WIDTH_PX, TILE_HEIGHT_PX, |pixel| {
        // 1.0 on the edge of the diamond, 0.0 at its centre.
        let distance = ((pixel - half) / half).abs().element_sum();
        if distance > 1.0 {
            TRANSPARENT
        } else if distance > TILE_EDGE {
            TILE_EDGE_COLOR
        } else {
            TILE_COLOR
        }
    })
}

/// Draws a character: an ellipse filling the image.
fn write_character(path: &Path) -> std::io::Result<()> {
    let half = size(CHARACTER_WIDTH_PX, CHARACTER_HEIGHT_PX) / 2.0;
    write_image(path, CHARACTER_WIDTH_PX, CHARACTER_HEIGHT_PX, |pixel| {
        if ((pixel - half) / half).length_squared() > 1.0 {
            TRANSPARENT
        } else {
            CHARACTER_COLOR
        }
    })
}

/// Draws the orb: a white disc whose opacity fades from its centre to its edge.
fn write_orb(path: &Path) -> std::io::Result<()> {
    let half = size(ORB_IMAGE_PX, ORB_IMAGE_PX) / 2.0;
    write_image(path, ORB_IMAGE_PX, ORB_IMAGE_PX, |pixel| {
        let fade = (1.0 - ((pixel - half) / half).length()).clamp(0.0, 1.0);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "an opacity from 0 to 1 times 255, rounded, fits in a `u8`"
        )]
        let alpha = (fade * f32::from(u8::MAX)).round() as u8;
        [u8::MAX, u8::MAX, u8::MAX, alpha]
    })
}

/// Writes a PNG image of `width` by `height` pixels, each pixel coloured by `color` from the
/// position of its centre.
fn write_image(
    path: &Path,
    width: u16,
    height: u16,
    color: impl Fn(Vec2) -> [u8; 4],
) -> std::io::Result<()> {
    let pixels: Vec<u8> = (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .flat_map(|(x, y)| color(size(x, y) + Vec2::splat(0.5)))
        .collect();
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, u32::from(width), u32::from(height));
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&pixels)?;
    writer.finish()?;
    std::fs::write(path, bytes)
}

/// A size in pixels, as a vector.
fn size(width: u16, height: u16) -> Vec2 {
    Vec2::new(f32::from(width), f32::from(height))
}
