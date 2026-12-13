// The frame's point, spot and area lights and the tiles of the screen listing them (`gpu_lights.rs`, ADR 0044, ADR 0079),
// shared by the light culling, the lighting and the output. The shader including it declares `lighting`, a `Lighting` uniform,
// and `tile_lights`, an `array<u32>` in storage.
//
// `tile_lights` holds one list per tile, row by row from the top-left tile, each `max_lights_per_tile + 1` values
// long: how many lights touch the tile (more than it lists when it overflows), then the indices of those it lists
// in `lights`, in their order there: the brightest first.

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
    // Its kind (`LIGHT_POINT`, `LIGHT_SPOT`, `LIGHT_AREA`) in the high half; in the low half, the channel of the shadow mask
    // holding its shadows this frame, all set for none: read through `light_kind` and `light_shadow_channel`.
    channel_and_kind: u32,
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
// Bits of `Light::channel_and_kind` holding the shadow channel (`CHANNEL_BITS` in `light_list.rs`).
const CHANNEL_BITS: u32 = 16u;
const CHANNEL_MASK: u32 = (1u << CHANNEL_BITS) - 1u;

// The kind of `light`.
fn light_kind(light: Light) -> u32 {
    return light.channel_and_kind >> CHANNEL_BITS;
}

// The channel of the shadow mask holding the shadows of `light` this frame, or `NO_SHADOW`.
fn light_shadow_channel(light: Light) -> u32 {
    let channel = light.channel_and_kind & CHANNEL_MASK;
    return select(channel, NO_SHADOW, channel == CHANNEL_MASK);
}

// The shadow channel of a light casting no shadow this frame (`NO_SHADOW` in `light_list.rs`).
const NO_SHADOW: u32 = 0xffffffffu;

// The frame's lighting (`GpuLighting` in `gpu_lights.rs`).
struct Lighting {
    // Towards the directional light, a unit direction of the world; `w` unused.
    sun_direction: vec4<f32>,
    // Illuminance of a surface facing the directional light, lux, per color component: zero without one.
    sun_illuminance: vec4<f32>,
    // Illuminance of a surface facing up from the sky, and of one facing down from the ground, lux.
    sky_illuminance: vec4<f32>,
    ground_illuminance: vec4<f32>,
    // What shows where nothing was drawn, linear, as shown: not lit, not exposed.
    clear_color: vec4<f32>,
    // Multiplies luminance into the value shown (`Exposure::scale`).
    exposure: f32,
    light_count: u32,
    // Not 0: base colors are taken as white and emission left out, to show the light alone.
    shows_light_alone: u32,
    // Not 0: each pixel reads the lights its tile lists; 0: every light, to compare.
    culls_lights: u32,
    // Tiles along a row of the screen.
    tile_columns: u32,
    // Pixels along each side of a tile.
    tile_size: u32,
    // Lights a tile lists, at most.
    max_lights_per_tile: u32,
    // The channel of the shadow mask holding the directional light's shadows, or `NO_SHADOW`.
    sun_shadow_channel: u32,
}

// Where the list of the tile holding `pixel` starts in `tile_lights`.
fn tile_list(pixel: vec2<u32>) -> u32 {
    let tile = pixel / lighting.tile_size;
    return (tile.y * lighting.tile_columns + tile.x) * (lighting.max_lights_per_tile + 1u);
}

// How many lights touch the tile whose list starts at `list`: more than it lists when it overflows.
fn tile_light_count(list: u32) -> u32 {
    return tile_lights[list];
}

// The index in `lights` of the `rank`-th light the tile whose list starts at `list` lists.
fn tile_light(list: u32, rank: u32) -> u32 {
    return tile_lights[list + 1u + rank];
}
