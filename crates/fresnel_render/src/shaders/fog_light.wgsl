// The frame's lighting as the mist of the volumetric fog's grid takes it (ADR 0080): where a column of cells finds
// its lights, and what the mist scatters of the lights no list holds. Follows `light_records.wgsl` and
// `fog_grid.wgsl`; the shader including it declares `lighting`, the frame's `Lighting`.

// Where the list of the lights reaching the column of cells `column` starts in `tile_lights`: lists as long as the
// tiles' (`light_tiles.wgsl`), row by row.
fn fog_column_list(column: vec2<u32>) -> u32 {
    return (column.y * fog_grid.cells.x + column.x) * (lighting.max_lights_per_tile + 1u);
}

// The light the mist scatters towards the camera from the ambient light, per unit of what it scatters: the mean
// radiance of a sky and a ground of uniform radiance (their illuminance over π) over the sphere, an isotropic
// mist scattering it evenly.
fn mist_ambient_radiance() -> vec3<f32> {
    return (lighting.sky_illuminance.rgb + lighting.ground_illuminance.rgb) / (2.0 * PI);
}

// What an isotropic mist scatters towards the camera of light reaching it from one direction, per unit of what it
// scatters and of that light's illuminance: an even share over the sphere.
const ISOTROPIC_PHASE: f32 = 1.0 / (4.0 * PI);

// The light the mist above the grid scatters towards the camera, per unit of what it scatters: the ambient light's and
// the directional light's, which nothing shadows above what the frame shows. The other lights' are left out: what
// lights stand more than the grid's headroom above everything in view light of the mist is not found.
fn mist_open_air_radiance() -> vec3<f32> {
    return mist_ambient_radiance() + lighting.sun_illuminance.rgb * ISOTROPIC_PHASE;
}
