// The film grain (`film_grain.rs`, ADR 0080), added to the encoded picture by whichever pass dithers it into the
// surface: the output (`output.wgsl`) or the edge anti-aliasing's last (`fxaa.wgsl`, `smaa.wgsl`), so that nothing
// smooths it. Follows `filters.wgsl` and `dither.wgsl`; the shader including it says where it is bound,
// `FILM_GRAIN_GROUP`.

// `GpuFilmGrain` in `film_grain.rs`.
struct FilmGrain {
    // The most the grain moves a pixel's encoded brightness, each way: 0 for none.
    strength: f32,
    // The frame's number: the grain changes each frame.
    seed: u32,
}

@group(FILM_GRAIN_GROUP) @binding(0)
var<uniform> film_grain: FilmGrain;

// `encoded`, the sRGB encoding of a pixel at `pixel` from 0 to 1, with the frame's grain: the same noise on red,
// green and blue, as a black and white film's, triangular as the dithering's, strongest in the middle tones and
// fading to none on black and white.
fn grained(encoded: vec3<f32>, pixel: vec2<i32>) -> vec3<f32> {
    if film_grain.strength <= 0.0 {
        return encoded;
    }
    let first = pcg(u32(pixel.x) + pcg(u32(pixel.y) + pcg(film_grain.seed)));
    let noise = unit_noise(first) + unit_noise(pcg(first)) - 1.0;
    let brightness = saturate(luminance(encoded));
    let middle_tones = 4.0 * brightness * (1.0 - brightness);
    return saturate(encoded + noise * film_grain.strength * middle_tones);
}
