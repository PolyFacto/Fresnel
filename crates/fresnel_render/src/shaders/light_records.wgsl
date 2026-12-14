// What the GPU holds of each point, spot and area light (`light_list.rs`, ADR 0043, ADR 0079): its record and its
// shape, read by the lighting, the light culling, the volumetric fog and the output through `light_tiles.wgsl`, and
// by the shadows, which weigh where each light casting shadows lights most (`shadow_settings.wgsl`, ADR 0083).

// What the lighting reads of every light (`GpuLight` in `light_list.rs`): 32 bytes. Its bounding sphere and its
// shape lie in buffers of their own, at the same index.
struct Light {
    // Meters.
    position: vec3<f32>,
    // Meters beyond which it lights nothing.
    range_m: f32,
    // Luminous intensity, candelas, per color component: a spot's before its cone masks it, an area light's along
    // its normal.
    intensity_cd: vec3<f32>,
    // Its kind (`LIGHT_POINT`, `LIGHT_SPOT`, `LIGHT_AREA`) in the high half; in the low half, the slot of the shadows
    // holding its shadows this frame, all set for none: read through `light_kind` and `light_shadow_slot`.
    slot_and_kind: u32,
}

// A spot's or an area light's shape (`GpuLightShape` in `light_list.rs`): 32 bytes.
//
// A spot's: in `first`, the way it shines (a unit vector, its cone's axis) and the cosine of its cone's half angle,
// where its edge ends; in `second.x`, one over its edge's width, in the cosine of the angle from the axis.
// An area light's: half its width and half its height, vectors of the world from its center, in `first.xyz` and
// `second.xyz`; their cross product faces its lit side.
struct LightShape {
    first: vec4<f32>,
    second: vec4<f32>,
}

// The kinds of lights (`LightKind` in `light_list.rs`).
const LIGHT_POINT: u32 = 0u;
const LIGHT_SPOT: u32 = 1u;
const LIGHT_AREA: u32 = 2u;
// Bits of `Light::slot_and_kind` holding the shadow slot (`SLOT_BITS` in `light_list.rs`).
const SLOT_BITS: u32 = 16u;
const SLOT_MASK: u32 = (1u << SLOT_BITS) - 1u;

// The shadow slot of a light casting no shadow this frame (`NO_SHADOW` in `light_list.rs`).
const NO_SHADOW: u32 = 0xffffffffu;

// The kind of `light`.
fn light_kind(light: Light) -> u32 {
    return light.slot_and_kind >> SLOT_BITS;
}

// The slot of the shadows holding the shadows of `light` this frame, or `NO_SHADOW`.
fn light_shadow_slot(light: Light) -> u32 {
    let slot = light.slot_and_kind & SLOT_MASK;
    return select(slot, NO_SHADOW, slot == SLOT_MASK);
}
