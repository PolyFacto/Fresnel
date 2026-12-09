// The tonemappers (`Tonemapping` in `tonemapping.rs`, ADR 0045): exposed linear light, 1 for white and above for
// brighter, to linear colors the screen shows, from 0 to 1. Both keep middle grey (18 %) where it is.

// `Tonemapping` in `tonemapping.rs`.
const TONEMAP_AGX: u32 = 0u;
const TONEMAP_ACES_FILMIC: u32 = 1u;

// The grey reflecting 18 % of the light: perceptually halfway between black and white, shown as it is.
const MIDDLE_GREY: f32 = 0.18;
// The brightest value the screen shows.
const DISPLAY_WHITE: f32 = 1.0;

// AgX, as Blender 4 shows it: within 2/255 on average of Blender 4.5's view transform (ADR 0045).
//
// Ported from Godot Engine's `tonemap_agx` and `allenwp_curve` (`servers/rendering/renderer_rd/shaders/effects/
// tonemap.glsl`), themselves approximating Eary Chow's AgX, which Blender uses
// (https://allenwp.com/blog/2025/05/29/allenwp-tonemapping-curve/). Godot Engine's license:
//
//   Copyright (c) 2014-present Godot Engine contributors (see AUTHORS.md).
//   Copyright (c) 2007-2014 Juan Linietsky, Ariel Manzur.
//
//   Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated
//   documentation files (the "Software"), to deal in the Software without restriction, including without
//   limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the
//   Software, and to permit persons to whom the Software is furnished to do so, subject to the following
//   conditions:
//
//   The above copyright notice and this permission notice shall be included in all copies or substantial
//   portions of the Software.
//
//   THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED
//   TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL
//   THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF
//   CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
//   DEALINGS IN THE SOFTWARE.

// Linear Rec. 709 to Rec. 2020, then AgX's inset: the primaries pulled toward white and rotated, so that bright
// saturated colors desaturate on their way to white instead of skewing.
const AGX_INSET: mat3x3<f32> = mat3x3<f32>(
    0.544814746488245, 0.140416948464053, 0.0888104196149096,
    0.373787398372697, 0.754137554567394, 0.178871756420858,
    0.0813978551390581, 0.105445496968552, 0.732317823964232,
);
// AgX's outset, giving back the chroma the inset took, then Rec. 2020 to linear Rec. 709.
const AGX_OUTSET: mat3x3<f32> = mat3x3<f32>(
    1.96488741169489, -0.299313364904742, -0.164352742528393,
    -0.855988495690215, 1.32639796461980, -0.238183969428088,
    -0.108898916004672, -0.0270845997150571, 1.40253671195648,
);
// The curve's contrast (the toe's power) and the value it brings to white: Blender's.
const AGX_CONTRAST: f32 = 1.25;
const AGX_WHITE: f32 = 16.29;
// The toe, x^c / (x^c + a), meets middle grey: a = (1 / g − 1) g^c.
const AGX_TOE_A: f32 = (1.0 / MIDDLE_GREY - 1.0) * pow(MIDDLE_GREY, AGX_CONTRAST);
// The toe's slope at middle grey, which the shoulder continues: c a g^(c−1) / (g^c + a)², that is c (1 − g).
const AGX_SLOPE: f32 = AGX_CONTRAST * (1.0 - MIDDLE_GREY);
// How far above middle grey the shoulder rises.
const AGX_SHOULDER_HEIGHT: f32 = DISPLAY_WHITE - MIDDLE_GREY;
// The shoulder's term reaching the display's white at `AGX_WHITE`.
const AGX_SHOULDER_W: f32 =
    (AGX_WHITE - MIDDLE_GREY) * (AGX_WHITE - MIDDLE_GREY) / AGX_SHOULDER_HEIGHT * AGX_SLOPE;

// AgX's curve on each channel: a power sigmoid's toe below middle grey, a Reinhard-like shoulder above it.
fn agx_curve(x: vec3<f32>) -> vec3<f32> {
    let above = x - MIDDLE_GREY;
    let sloped = AGX_SLOPE * above;
    let shoulder = sloped * (1.0 + above / AGX_SHOULDER_W) / (1.0 + sloped / AGX_SHOULDER_HEIGHT) + MIDDLE_GREY;
    let powered = pow(x, vec3<f32>(AGX_CONTRAST));
    let toe = powered / (powered + AGX_TOE_A);
    return select(shoulder, toe, x < vec3<f32>(MIDDLE_GREY));
}

fn agx(color: vec3<f32>) -> vec3<f32> {
    let inset = AGX_INSET * color;
    // Clipped before the outset: very bright inputs would turn cyan.
    return AGX_OUTSET * min(agx_curve(inset), vec3<f32>(DISPLAY_WHITE));
}

// ACES filmic: Stephen Hill's fit of ACES 1.0's reference rendering and sRGB output transforms (RRT and ODT).

// Linear Rec. 709 to ACES's AP1 primaries, with the RRT's desaturation.
const ACES_INPUT: mat3x3<f32> = mat3x3<f32>(
    0.59719, 0.07600, 0.02840,
    0.35458, 0.90834, 0.13383,
    0.04823, 0.01566, 0.83777,
);
// The ODT's desaturation, then AP1 to linear Rec. 709.
const ACES_OUTPUT: mat3x3<f32> = mat3x3<f32>(
    1.60475, -0.10208, -0.00327,
    -0.53108, 1.10813, -0.07276,
    -0.07367, -0.00605, 1.07602,
);
// The fit of the RRT and ODT: (v (v + a) − b) / (v (c v + d) + e).
const ACES_FIT_A: f32 = 0.0245786;
const ACES_FIT_B: f32 = 0.000090537;
const ACES_FIT_C: f32 = 0.983729;
const ACES_FIT_D: f32 = 0.4329510;
const ACES_FIT_E: f32 = 0.238081;
// The fit maps middle grey to 0.1: what it is given is first scaled so that it keeps middle grey, like AgX. The
// fit equals g at the root of (1 − g c) v² + (a − g d) v − (b + g e).
const ACES_QUADRATIC_A: f32 = 1.0 - MIDDLE_GREY * ACES_FIT_C;
const ACES_QUADRATIC_B: f32 = ACES_FIT_A - MIDDLE_GREY * ACES_FIT_D;
const ACES_QUADRATIC_C: f32 = -(ACES_FIT_B + MIDDLE_GREY * ACES_FIT_E);
const ACES_MIDDLE_GREY_INPUT: f32 = (-ACES_QUADRATIC_B
    + sqrt(ACES_QUADRATIC_B * ACES_QUADRATIC_B - 4.0 * ACES_QUADRATIC_A * ACES_QUADRATIC_C))
    / (2.0 * ACES_QUADRATIC_A);
const ACES_SCALE: f32 = ACES_MIDDLE_GREY_INPUT / MIDDLE_GREY;

fn aces_filmic(color: vec3<f32>) -> vec3<f32> {
    let v = ACES_INPUT * (color * ACES_SCALE);
    let fitted = (v * (v + ACES_FIT_A) - ACES_FIT_B) / (v * (ACES_FIT_C * v + ACES_FIT_D) + ACES_FIT_E);
    return ACES_OUTPUT * fitted;
}

// `color`, exposed linear light, as the screen shows it through the tonemapper `tonemapping`.
fn tonemap(color: vec3<f32>, tonemapping: u32) -> vec3<f32> {
    // Negative light (none yet) would skew the matrices.
    let light = max(color, vec3<f32>(0.0));
    if tonemapping == TONEMAP_ACES_FILMIC {
        return saturate(aces_filmic(light));
    }
    return saturate(agx(light));
}
