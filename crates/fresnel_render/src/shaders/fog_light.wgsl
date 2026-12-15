// The frame's lighting as the mist of the volumetric fog's grid takes it (ADR 0080): where a column of cells finds
// its lights, and what share of a light the mist scatters towards the camera. Follows `light_records.wgsl` and
// `fog_grid.wgsl`; the shader including it declares `lighting`, the frame's `Lighting`.

// Where the list of the lights reaching the column of cells `column` starts in `tile_lights`: lists as long as the
// tiles' (`light_tiles.wgsl`), row by row.
fn fog_column_list(column: vec2<u32>) -> u32 {
    return (column.y * fog_grid.cells.x + column.x) * (lighting.max_lights_per_tile + 1u);
}

// What an isotropic mist scatters towards the camera of light reaching it from one direction, per unit of what it
// scatters and of that light's illuminance: an even share over the sphere.
const ISOTROPIC_PHASE: f32 = 1.0 / (4.0 * PI);
