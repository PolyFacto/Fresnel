//! Tests of the post-processing effects, which tonemap HDR images and read the pixels back, on
//! the software adapter of the system, against the formulas of the effects written again here.

use fresnel_math::Vec3;

use super::*;
use crate::post::white_balance;
use crate::test_support::Pixels;
use crate::{
    AmbientLight, Bloom, ColorGrading, Exposure, ExposureOverrides, PostProcess, PostProcessVolume,
    Vignette, VolumeShape,
};

/// The HDR colours the effects are checked on: greys, saturated and bright colours.
const COLORS: [[f64; 3]; 6] = [
    [0.0, 0.0, 0.0],
    [0.18, 0.18, 0.18],
    [0.5, 0.25, 0.1],
    [0.05, 0.4, 0.8],
    [1.0, 1.0, 1.0],
    [3.0, 1.5, 0.2],
];

/// The middle grey the contrast turns the colours around, `MIDDLE_GREY` in `tonemap.wgsl`.
const MIDDLE_GREY: f64 = 0.18;

/// The size of the targets of the tests that look at the whole screen.
const SCREEN: (u32, u32) = (64, 32);

/// Settings with only `exposure` turned on.
fn exposed(ev: f32) -> PostProcess {
    PostProcess {
        exposure: Exposure { ev },
        ..PostProcess::default()
    }
}

/// Settings with only `bloom` turned on.
fn blooming(bloom: Bloom) -> PostProcess {
    PostProcess {
        bloom,
        ..PostProcess::default()
    }
}

/// The linear values of the sRGB colour `color`.
fn linear(color: [u8; 3]) -> [f64; 3] {
    color.map(srgb_to_linear)
}

/// The part of `color` that blooms above `threshold`, with a soft knee `knee` wide, as
/// `bloom.wgsl` computes it.
fn above_threshold(color: [f64; 3], threshold: f64, knee: f64) -> [f64; 3] {
    let brightness = color.into_iter().fold(0.0, f64::max);
    let soft = (brightness - threshold + knee).clamp(0.0, 2.0 * knee);
    let soft = soft * soft / (4.0 * knee + 1e-5);
    let part = soft.max(brightness - threshold) / brightness.max(1e-5);
    color.map(|channel| channel * part)
}

/// `color` graded by `grading`, as `tonemap.wgsl` computes it.
fn graded(color: [f64; 3], grading: &ColorGrading) -> [f64; 3] {
    let [fr, fg, fb] = linear(grading.filter);
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the colours of the tests are exact enough in `f32`, as the GPU computes them"
    )]
    let balanced = white_balance(grading.temperature, grading.tint)
        * Vec3::from_array(color.map(|channel| channel as f32));
    let balanced = [
        f64::from(balanced.x) * fr,
        f64::from(balanced.y) * fg,
        f64::from(balanced.z) * fb,
    ];
    let contrast = 1.0 + f64::from(grading.contrast);
    let contrasted =
        balanced.map(|channel| MIDDLE_GREY * (channel.max(1e-10) / MIDDLE_GREY).powf(contrast));
    let grey = 0.2126 * contrasted[0] + 0.7152 * contrasted[1] + 0.0722 * contrasted[2];
    let saturation = 1.0 + f64::from(grading.saturation);
    std::array::from_fn(|channel| {
        let saturated = (grey + (contrasted[channel] - grey) * saturation).max(0.0);
        let lifted = (saturated * f64::from(grading.gain[channel])
            + f64::from(grading.lift[channel]))
        .max(0.0);
        lifted.powf(1.0 / f64::from(grading.gamma[channel]))
    })
}

/// The pixel the tonemapping draws for the HDR colour `color` at `(x, y)` of a target of
/// `SCREEN`, under `vignette`, as `tonemap.wgsl` computes it.
fn vignetted(color: [f64; 3], vignette: &Vignette, (x, y): (u32, u32)) -> [u8; 4] {
    let uv = [
        (f64::from(x) + 0.5) / f64::from(SCREEN.0),
        (f64::from(y) + 0.5) / f64::from(SCREEN.1),
    ];
    let reach = f64::from(vignette.intensity) * 3.0;
    let distance = uv.map(|uv| (uv - 0.5).abs() * reach);
    let falloff = (1.0 - distance[0] * distance[0] - distance[1] * distance[1])
        .clamp(0.0, 1.0)
        .powf(f64::from(vignette.smoothness) * 5.0);
    let edge = linear(vignette.color);
    let tonemapped = pbr_neutral(color);
    let mut pixel = [u8::MAX; 4];
    for (channel, value) in pixel.iter_mut().take(3).enumerate() {
        *value =
            linear_to_srgb(tonemapped[channel] * (edge[channel] + (1.0 - edge[channel]) * falloff));
    }
    pixel
}

/// Checks that every pixel of `pixels`, a target of `SCREEN`, is `expected`, within 1.
fn assert_every_pixel(pixels: &Pixels, expected: [u8; 4], what: &str) {
    for y in 0..SCREEN.1 {
        for x in 0..SCREEN.0 {
            assert_close(
                pixels.at(x, y),
                expected,
                &format!("{what}, pixel ({x}, {y})"),
            );
        }
    }
}

#[test]
fn effects_left_at_their_defaults_draw_as_without_post_processing() {
    let gpu = Gpu::shared();
    let mut tonemap = gpu.tonemap_pass();
    for color in COLORS {
        let pixels = gpu
            .post_process(&mut tonemap, &PostProcess::default(), color, (1, 1))
            .exact();
        assert_close(pixels.at(0, 0), tonemapped(color), &format!("{color:?}"));
    }
    // The bloom, turned off, has created no texture.
    assert_eq!(tonemap.bloom().levels(), 0);

    let mut assets = TestAssets::new();
    assets.write("white.png", 4, 4, [255, 255, 255, 255]);
    let image = assets.load("white.png");
    let mut frame = gpu.frame(config());
    let mut world = world(WorldPos::ZERO);
    world.spawn(Sprite::new(image, WorldPos::ZERO));
    world.insert_resource(AmbientLight::uniform([255; 3], 4.0));
    let without = gpu.draw(&mut frame, &mut world, &assets.assets, REFERENCE);
    world.spawn(PostProcessVolume::global(PostProcess::default()));
    let with = gpu.draw(&mut frame, &mut world, &assets.assets, REFERENCE);
    for y in 0..REFERENCE.1 {
        assert_eq!(without.row(y, 0..REFERENCE.0), with.row(y, 0..REFERENCE.0));
    }
}

#[test]
fn exposure_scales_the_image_by_its_stops() {
    let gpu = Gpu::shared();
    let mut tonemap = gpu.tonemap_pass();
    for ev in [1.0, -1.0, 2.5] {
        for color in COLORS {
            let drawn = gpu
                .post_process(&mut tonemap, &exposed(ev), color, (1, 1))
                .exact()
                .at(0, 0);
            let scale = f64::from(ev).exp2();
            let expected = tonemapped(color.map(|channel| channel * scale));
            assert_close(drawn, expected, &format!("{color:?} at {ev} EV"));
        }
    }
}

#[test]
fn bloom_of_an_even_image_adds_the_light_above_the_threshold() {
    let gpu = Gpu::shared();
    let mut tonemap = gpu.tonemap_pass();
    let bloom = Bloom {
        intensity: 0.5,
        threshold: 1.0,
        soft_knee: 0.5,
        ..Bloom::default()
    };
    // Below the knee, in it, and above the threshold.
    for color in [
        [0.4, 0.3, 0.2],
        [0.8, 0.6, 0.1],
        [2.0, 1.0, 0.5],
        [6.0, 6.0, 6.0],
    ] {
        let bloomed = above_threshold(color, 1.0, 0.5);
        let expected = tonemapped(std::array::from_fn(|channel| {
            color[channel] + 0.5 * bloomed[channel]
        }));
        let pixels = gpu
            .post_process(&mut tonemap, &blooming(bloom), color, SCREEN)
            .exact();
        assert_every_pixel(&pixels, expected, &format!("{color:?}"));
    }
    assert!(tonemap.bloom().levels() > 1);

    // The exposure comes first, and the colour of the bloom multiplies its light.
    let post = PostProcess {
        exposure: Exposure { ev: 1.0 },
        bloom: Bloom {
            color: [255, 128, 0],
            soft_knee: 0.0,
            ..bloom
        },
        ..PostProcess::default()
    };
    let color = [1.5, 1.0, 0.5];
    let exposed = color.map(|channel| channel * 2.0);
    let bloomed = above_threshold(exposed, 1.0, 0.0);
    let tint = linear([255, 128, 0]);
    let expected = tonemapped(std::array::from_fn(|channel| {
        exposed[channel] + 0.5 * bloomed[channel] * tint[channel]
    }));
    let pixels = gpu.post_process(&mut tonemap, &post, color, SCREEN).exact();
    assert_every_pixel(&pixels, expected, "exposed and tinted");
}

#[test]
fn bloom_reads_the_image_of_the_frame_after_the_screen_changed_size_while_it_was_off() {
    let gpu = Gpu::shared();
    let mut tonemap = gpu.tonemap_pass();
    let bloom = blooming(Bloom {
        intensity: 1.0,
        soft_knee: 0.0,
        ..Bloom::default()
    });
    gpu.post_process(&mut tonemap, &bloom, [8.0; 3], SCREEN);
    // Off, on a smaller screen, then on again on the first size, over another image.
    gpu.post_process(&mut tonemap, &PostProcess::default(), [8.0; 3], (16, 8));
    assert_eq!(tonemap.bloom().levels(), 0);
    let color = [3.0, 2.0, 1.5];
    let bloomed = above_threshold(color, 1.0, 0.0);
    let expected = tonemapped(std::array::from_fn(|channel| {
        color[channel] + bloomed[channel]
    }));
    let pixels = gpu
        .post_process(&mut tonemap, &bloom, color, SCREEN)
        .exact();
    assert_every_pixel(&pixels, expected, "after the sizes changed");
}

#[test]
fn bloom_of_an_infinite_sprite_does_not_spread_over_the_screen() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    assets.write("white.png", 4, 4, [255, 255, 255, 255]);
    let image = assets.load("white.png");
    let grey = [60, 60, 60];
    let mut frame = gpu.frame(RenderConfig {
        clear_color: grey,
        ..config()
    });

    // The sprite covers the rows 14 to 17 and the columns 30 to 33, lit beyond any half float,
    // as many additive particles can add up to.
    let mut world = world(WorldPos::ZERO);
    world.spawn(Sprite::new(image, WorldPos::ZERO));
    world.insert_resource(AmbientLight::uniform([255; 3], f32::INFINITY));
    world.spawn(PostProcessVolume::global(blooming(Bloom {
        intensity: 1.0,
        ..Bloom::default()
    })));
    let pixels = gpu.draw(&mut frame, &mut world, &assets.assets, REFERENCE);
    // Away from the sprite, the background is drawn, brightened by the bloom, not darkened by
    // values that are not numbers.
    for (x, y) in [(0, 0), (63, 31), (10, 16), (50, 16), (32, 2), (32, 29)] {
        let [r, g, b, _] = pixels.at(x, y);
        assert!(
            r >= grey[0] && r == g && g == b,
            "({x}, {y}): {:?}",
            pixels.at(x, y)
        );
    }
}

#[test]
fn infinite_pixels_go_through_every_effect_as_the_largest_half_float() {
    let gpu = Gpu::shared();
    let mut tonemap = gpu.tonemap_pass();
    let post = PostProcess {
        exposure: Exposure { ev: 1.0 },
        bloom: Bloom {
            intensity: 1.0,
            ..Bloom::default()
        },
        color_grading: ColorGrading {
            temperature: 0.3,
            contrast: 0.5,
            saturation: -0.5,
            ..ColorGrading::default()
        },
        vignette: Vignette {
            intensity: 0.5,
            ..Vignette::default()
        },
    };
    for largest in [[65_504.0; 3], [65_504.0, 1.0, 0.2]] {
        let infinite = largest.map(|channel| {
            if channel > 1.0 {
                f64::INFINITY
            } else {
                channel
            }
        });
        let expected = gpu
            .post_process(&mut tonemap, &post, largest, SCREEN)
            .exact();
        let drawn = gpu
            .post_process(&mut tonemap, &post, infinite, SCREEN)
            .exact();
        for (x, y) in [(0, 0), (63, 31), (10, 16), (32, 16)] {
            assert_eq!(
                drawn.at(x, y),
                expected.at(x, y),
                "{infinite:?} at ({x}, {y})"
            );
        }
        // The centre, where the vignette does not reach, is drawn as the brightest colour.
        let centre = drawn.at(32, 16);
        assert!(
            centre[..3].iter().all(|&channel| channel >= 250),
            "{centre:?}"
        );
    }
}

#[test]
fn bloom_spreads_the_light_of_a_bright_sprite_around_it() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    assets.write("white.png", 4, 4, [255, 255, 255, 255]);
    let image = assets.load("white.png");
    let mut frame = gpu.frame(config());

    // The sprite covers the rows 14 to 17 and the columns 30 to 33, lit far above white, over a
    // black background.
    let mut world = world(WorldPos::ZERO);
    world.spawn(Sprite::new(image, WorldPos::ZERO));
    world.insert_resource(AmbientLight::uniform([255; 3], 16.0));
    let without = gpu.draw(&mut frame, &mut world, &assets.assets, REFERENCE);
    assert_eq!(without.at(40, 16), BACKGROUND);

    world.spawn(PostProcessVolume::global(blooming(Bloom {
        intensity: 1.0,
        ..Bloom::default()
    })));
    let with = gpu.draw(&mut frame, &mut world, &assets.assets, REFERENCE);
    // The light fades away from the sprite, on both sides, and reaches far from it.
    let right: Vec<u8> = [34, 36, 40, 48, 60].map(|x| with.at(x, 16)[0]).to_vec();
    assert!(right.windows(2).all(|pair| pair[0] > pair[1]), "{right:?}");
    let left: Vec<u8> = [29, 27, 23, 15, 3].map(|x| with.at(x, 16)[0]).to_vec();
    assert!(left.windows(2).all(|pair| pair[0] > pair[1]), "{left:?}");
    assert!(with.at(60, 16)[0] > 0 && with.at(3, 2)[0] > 0, "{right:?}");
    // The light is white, as the sprite.
    let [r, g, b, _] = with.at(40, 16);
    assert!(r == g && g == b, "{:?}", with.at(40, 16));
}

#[test]
fn color_grading_follows_its_formula() {
    let gpu = Gpu::shared();
    let mut tonemap = gpu.tonemap_pass();
    let neutral = ColorGrading::default();
    let gradings = [
        ColorGrading {
            temperature: 0.5,
            ..neutral
        },
        ColorGrading {
            temperature: -0.7,
            tint: 0.4,
            ..neutral
        },
        ColorGrading {
            filter: [255, 200, 150],
            ..neutral
        },
        ColorGrading {
            contrast: 0.5,
            ..neutral
        },
        ColorGrading {
            contrast: -0.5,
            ..neutral
        },
        ColorGrading {
            saturation: 0.5,
            ..neutral
        },
        ColorGrading {
            lift: [0.05, 0.0, -0.02],
            gamma: [1.5, 1.0, 0.8],
            gain: [1.2, 1.0, 0.9],
            ..neutral
        },
        ColorGrading {
            temperature: 0.3,
            tint: -0.2,
            filter: [240, 255, 230],
            contrast: 0.2,
            saturation: -0.3,
            lift: [0.01; 3],
            gamma: [1.1; 3],
            gain: [0.9; 3],
        },
    ];
    for color_grading in gradings {
        let post = PostProcess {
            color_grading,
            ..PostProcess::default()
        };
        for color in COLORS {
            let drawn = gpu
                .post_process(&mut tonemap, &post, color, (1, 1))
                .exact()
                .at(0, 0);
            let expected = tonemapped(graded(color, &color_grading));
            assert_close(drawn, expected, &format!("{color:?} by {color_grading:?}"));
        }
    }
}

#[test]
fn color_grading_keeps_the_middle_grey_and_turns_grey() {
    let gpu = Gpu::shared();
    let mut tonemap = gpu.tonemap_pass();
    let mut grade = |color_grading, color| {
        let post = PostProcess {
            color_grading,
            ..PostProcess::default()
        };
        gpu.post_process(&mut tonemap, &post, color, (1, 1))
            .exact()
            .at(0, 0)
    };
    let grey = [MIDDLE_GREY; 3];
    let contrasted = ColorGrading {
        contrast: 0.8,
        ..ColorGrading::default()
    };
    assert_close(grade(contrasted, grey), tonemapped(grey), "middle grey");
    let colourless = ColorGrading {
        saturation: -1.0,
        ..ColorGrading::default()
    };
    let [r, g, b, _] = grade(colourless, [0.6, 0.2, 0.05]);
    assert!(r == g && g == b, "{r} {g} {b}");
    let warmer = ColorGrading {
        temperature: 0.6,
        ..ColorGrading::default()
    };
    let [r, _, b, _] = grade(warmer, [0.5; 3]);
    assert!(r > b, "{r} {b}");
    // A gamma of zero is kept above it: white stays white instead of turning into no number.
    let flat = ColorGrading {
        gamma: [0.0; 3],
        ..ColorGrading::default()
    };
    assert_close(grade(flat, [1.0; 3]), tonemapped([1.0; 3]), "gamma of zero");
}

#[test]
fn vignette_darkens_the_edges_and_keeps_the_centre() {
    let gpu = Gpu::shared();
    let mut tonemap = gpu.tonemap_pass();
    let grey = [0.5; 3];
    for vignette in [
        Vignette {
            intensity: 0.5,
            ..Vignette::default()
        },
        Vignette {
            intensity: 0.8,
            smoothness: 0.6,
            color: [200, 0, 0],
        },
    ] {
        let post = PostProcess {
            vignette,
            ..PostProcess::default()
        };
        let pixels = gpu.post_process(&mut tonemap, &post, grey, SCREEN).exact();
        for pixel in [(0, 0), (63, 31), (0, 15), (31, 0), (20, 10), (31, 15)] {
            assert_close(
                pixels.at(pixel.0, pixel.1),
                vignetted(grey, &vignette, pixel),
                &format!("{vignette:?} at {pixel:?}"),
            );
        }
        assert_close(pixels.at(31, 15), tonemapped(grey), "centre");
        // Darker from the centre to the corners.
        let green = [(0, 0), (20, 10), (31, 15)].map(|(x, y)| pixels.at(x, y)[1]);
        assert!(
            green[0] < green[1] && green[1] < green[2],
            "{vignette:?}: {green:?}"
        );
    }
}

#[test]
fn the_volume_at_the_camera_sets_the_effects() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    assets.write("white.png", 4, 4, [255, 255, 255, 255]);
    let image = assets.load("white.png");
    let mut frame = gpu.frame(config());
    let mut local = world(WorldPos::ZERO);
    local.spawn(Sprite::new(image, WorldPos::ZERO));
    let mut global = world(WorldPos::ZERO);
    global.spawn(Sprite::new(image, WorldPos::ZERO));
    global.spawn(PostProcessVolume::global(exposed(-1.0)));
    let mut draw = |world: &mut World| gpu.draw(&mut frame, world, &assets.assets, REFERENCE);
    let without = draw(&mut local);

    // A local volume around the camera darkens the frame as the same settings set everywhere.
    let volume = local.spawn((
        Position::new(WorldPos::ZERO),
        PostProcessVolume {
            shape: VolumeShape::Circle { radius: 1.0 },
            exposure: ExposureOverrides { ev: Some(-1.0) },
            ..PostProcessVolume::default()
        },
    ));
    let inside = draw(&mut local);
    let everywhere = draw(&mut global);
    for y in 0..REFERENCE.1 {
        assert_eq!(
            inside.row(y, 0..REFERENCE.0),
            everywhere.row(y, 0..REFERENCE.0)
        );
    }
    assert!(inside.at(32, 16)[0] < without.at(32, 16)[0]);

    // Away from the camera, it no longer applies.
    local
        .get_mut::<Position>(volume)
        .unwrap()
        .teleport(WorldPos::new(20.0, 20.0, 0.0));
    let outside = draw(&mut local);
    for y in 0..REFERENCE.1 {
        assert_eq!(
            outside.row(y, 0..REFERENCE.0),
            without.row(y, 0..REFERENCE.0)
        );
    }
}
