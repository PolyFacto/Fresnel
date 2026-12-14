// The shadows' settings (`shadow_pass.rs`, ADR 0053, ADR 0083), and what the shaders reading them share. The shader
// including it declares `shadow`, a `ShadowSettings` uniform: the shadows' passes through `shadow_group.wgsl`, the
// passes reading the shadows through `shadow_mask.wgsl`. Follows `light_records.wgsl`.
//
// Every light casting shadows in view holds a slot, from frame to frame. A pixel of the shadows covers
// `scale`×`scale` pixels of the screen; each of its four channels holds the shadows of one of the lights lighting
// it most, and the pixel's slots, a `u32` beside it, say whose: `PIXEL_SLOT_BITS` per channel, from the first
// channel in the lowest bits, `NO_SLOT` for a channel holding none, and above them `CROWDED` where lights were left
// without their shadows (`shadow_march.wgsl`).

// A light casting shadows, in its slot (`GpuShadowSlot` in `shadow_pass.rs`): 96 bytes.
struct ShadowSlot {
    // Towards the directional light, a unit direction (`w`: `SUN`), where a point, spot or area light casts from
    // (`w`: `POINT`), or nothing (`w`: `NO_LIGHT`).
    caster: vec4<f32>,
    // In `x`, meters: how far a pixel looks towards the directional light, or how far a light casts. In `y`, how
    // bright the light is: the luminance of the directional light's illuminance (lux), or of a light's intensity
    // (candelas). `zw` unused.
    reach: vec4<f32>,
    // A point, spot or area light as the lighting reads it: where its light reaches, through its cone, on its lit
    // side.
    light: Light,
    shape: LightShape,
}

// `GpuShadowSettings` in `shadow_pass.rs`.
struct ShadowSettings {
    slots: array<ShadowSlot, 32>,
    // Screen pixels along each side of a pixel of the shadows: 1 or 2.
    scale: u32,
    // Depths read along each way towards a light.
    steps: u32,
    // The frame's number: what moves the noise from frame to frame.
    frame: u32,
    // A bit per slot whose light just took it: its history belongs to another light, or to none.
    new_slots: u32,
    // Meters behind the front of what the camera sees taken as filled, where its back is unknown.
    thickness_m: f32,
    // Not 0: the history holds the previous frame.
    has_history: u32,
    // How much the depth buffer's value grows per meter along the view.
    depth_per_meter: f32,
    // Slots up to the last one holding a light: the others hold none.
    slot_count: u32,
    // Lights a pixel casts the shadows of, at most: from 1 to `SHADOW_CHANNELS`.
    max_lights: u32,
}

// What `ShadowSlot::caster.w` says of the slot (`LightKind` in `shadow_pass.rs`).
const NO_LIGHT: u32 = 0u;
const SUN: u32 = 1u;
const POINT: u32 = 2u;

// Channels of a pixel of the shadows: one light each.
const SHADOW_CHANNELS: u32 = 4u;
// Bits of a pixel's slots naming each channel's slot (`PIXEL_SLOT_BITS` in `shadow_pass.rs`), and the slot naming
// none: all of them set.
const PIXEL_SLOT_BITS: u32 = 6u;
const NO_SLOT: u32 = (1u << PIXEL_SLOT_BITS) - 1u;
// The bits of a pixel's slots naming its channels' slots; the bit above them, `CROWDED`.
const PIXEL_SLOTS_MASK: u32 = (1u << (SHADOW_CHANNELS * PIXEL_SLOT_BITS)) - 1u;
const CROWDED: u32 = 1u << (SHADOW_CHANNELS * PIXEL_SLOT_BITS);
// A pixel's slots naming none in every channel.
const NO_SLOTS: u32 = PIXEL_SLOTS_MASK;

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

// The slot of `channel` among a pixel's `slots`: `NO_SLOT` for none.
fn slot_of(slots: u32, channel: u32) -> u32 {
    return (slots >> (channel * PIXEL_SLOT_BITS)) & NO_SLOT;
}

// Each channel's index, as a vector.
const CHANNEL_INDICES: vec4<u32> = vec4<u32>(0u, 1u, 2u, 3u);
// The first bit of each channel's slot among a pixel's slots.
const PIXEL_SLOT_SHIFTS: vec4<u32> = CHANNEL_INDICES * PIXEL_SLOT_BITS;

// The slots of a pixel's four channels at once. Comparing and choosing slots by vectors, never by arrays or
// components indexed in loops, keeps them in registers: indexed, the GPU spilled them to memory, and the march and
// the temporal pass cost three times as much (ADR 0083).
fn slots_of(slots: u32) -> vec4<u32> {
    return (vec4<u32>(slots) >> PIXEL_SLOT_SHIFTS) & vec4<u32>(NO_SLOT);
}

// A pixel's slots made of each channel's slot in `slots`.
fn packed_slots(slots: vec4<u32>) -> u32 {
    let shifted = slots << PIXEL_SLOT_SHIFTS;
    return shifted.x | shifted.y | shifted.z | shifted.w;
}

// Which of the channels of slots `held` hold `slot`: at most one, a pixel holding a light once.
fn holding(held: vec4<u32>, slot: u32) -> vec4<bool> {
    return held == vec4<u32>(slot);
}

// Values of another pixel taken into a pixel's channels: in `values`, by channel, the other's value for the same
// slot; in `found`, 1 where the other held that slot (or the channel holds none), 0 where it did not.
struct Matched {
    values: vec4<f32>,
    found: vec4<f32>,
}

// The value among `values`, of a pixel holding the slots `held`, of the light of `slot`, and 1 where it held it (or
// `slot` is none: then the value is 1); 1 and 0 where it did not hold it.
fn matched_slot(values: vec4<f32>, held: vec4<u32>, slot: u32) -> vec2<f32> {
    let is_held = holding(held, slot);
    let value = dot(values, select(vec4<f32>(0.0), vec4<f32>(1.0), is_held));
    let found = select(vec2<f32>(1.0, 0.0), vec2<f32>(value, 1.0), any(is_held));
    return select(found, vec2<f32>(1.0), slot == NO_SLOT);
}

// The `values` of a pixel of slots `slots`, taken into the channels of a pixel of slots `wanted`: a light's shadows
// are read in the channel it held there, wherever it was.
fn matched(values: vec4<f32>, slots: u32, wanted: u32) -> Matched {
    if (slots & PIXEL_SLOTS_MASK) == (wanted & PIXEL_SLOTS_MASK) {
        return Matched(values, vec4<f32>(1.0));
    }
    let held = slots_of(slots);
    let wanted_slots = slots_of(wanted);
    let x = matched_slot(values, held, wanted_slots.x);
    let y = matched_slot(values, held, wanted_slots.y);
    let z = matched_slot(values, held, wanted_slots.z);
    let w = matched_slot(values, held, wanted_slots.w);
    return Matched(vec4<f32>(x.x, y.x, z.x, w.x), vec4<f32>(x.y, y.y, z.y, w.y));
}
