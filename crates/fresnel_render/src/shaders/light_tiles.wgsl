// The frame's point, spot and area lights and the tiles of the screen listing them (`gpu_lights.rs`, ADR 0044, ADR 0079),
// shared by the light culling, the lighting, the volumetric fog and the output. The shader including it declares
// `lighting`, a `Lighting` uniform, and `tile_lights`, an `array<u32>` in storage. Follows `light_records.wgsl`.
//
// `tile_lights` holds one list per tile, row by row from the top-left tile, each `max_lights_per_tile + 1` values
// long: how many lights touch the tile (more than it lists when it overflows), then the indices of those it lists
// in `lights`, in their order there: the brightest first.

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
    // The slot of the shadows holding the directional light's shadows, or `NO_SHADOW`.
    sun_shadow_slot: u32,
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
