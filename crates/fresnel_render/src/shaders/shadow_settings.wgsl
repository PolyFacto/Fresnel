// The shadows' settings (`shadow_pass.rs`, ADR 0053), and what the shaders reading them share. The shader including
// it declares `shadow`, a `ShadowSettings` uniform: the shadows' passes through `shadow_group.wgsl`, the passes
// reading the shadows through `shadow_mask.wgsl`. A pixel of the shadows covers `scale`×`scale` pixels of the
// screen; each of its four channels holds the shadows of one light.

// `GpuShadowSettings` in `shadow_pass.rs`.
struct ShadowSettings {
    // Per channel: towards the directional light, a unit direction (`w`: `SUN`), a point light's position (`w`:
    // `POINT`), or nothing (`w`: `NO_LIGHT`).
    lights: array<vec4<f32>, 4>,
    // Per channel, meters: how far a pixel looks towards the directional light, or a point light's range.
    reaches: vec4<f32>,
    // Per channel, how much its light's shadows show, from 0 to 1: fading in after the light took the channel, out
    // before it gives it up.
    strengths: vec4<f32>,
    // Screen pixels along each side of a pixel of the shadows: 1 or 2.
    scale: u32,
    // Depths read along each way towards a light.
    steps: u32,
    // The frame's number: what moves the noise from frame to frame.
    frame: u32,
    // A bit per channel whose light just took it: its history belongs to another light, or to none.
    new_channels: u32,
    // Meters behind the front of what the camera sees taken as filled, where its back is unknown.
    thickness_m: f32,
    // Not 0: the history holds the previous frame.
    has_history: u32,
    // How much the depth buffer's value grows per meter along the view.
    depth_per_meter: f32,
}

// What `ShadowSettings::lights[channel].w` says of the channel (`LightKind` in `shadow_pass.rs`).
const NO_LIGHT: u32 = 0u;
const SUN: u32 = 1u;
const POINT: u32 = 2u;

// Channels: one light each.
const SHADOW_CHANNELS: u32 = 4u;

// Meters between two depths that tell nothing apart: the depth's own roughness, from pixel to pixel. Something must
// stand in front of a way by more to hide it (`shadow_march.wgsl`), and behind the back of what the screen shows
// by more to be another surface, hidden (`shadow_hidden.wgsl`).
const SHADOW_DEPTH_BIAS_M: f32 = 0.03;

// The weight of the texel at `corner` (0 or 1 along each axis) of the four whose centers surround a point
// `fraction` of the way from the first: bilinear filtering's.
fn bilinear_weight(corner: vec2<i32>, fraction: vec2<f32>) -> f32 {
    let along = 1.0 - abs(vec2<f32>(corner) - fraction);
    return along.x * along.y;
}

// The pixel of the screen whose center a pixel of the shadows at `position` (its center, in its own pixels)
// stands for, in the screen's pixels: the center of the screen pixels it covers.
fn screen_position(position: vec2<f32>) -> vec2<f32> {
    return position * f32(shadow.scale);
}
