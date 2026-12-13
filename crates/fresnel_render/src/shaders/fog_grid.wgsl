// The volumetric fog's grid (`volumetric_fog_pass.rs`, ADR 0080): cells aligned with the screen, `cells.x` across it
// and `cells.y` down it, and `cells.z` slices along the view, from a little before the nearest surface the frame shows
// to the farthest. The light culling finds those depths and lists the lights reaching each column of cells
// (`light_culling.wgsl`), the volumetric fog lights the cells and accumulates them towards the camera
// (`volumetric_fog.wgsl`), the lighting reads them (`lighting.wgsl`). The shader including it declares `fog_grid`, a
// `FogGrid` uniform. Follows `view.wgsl`, `gbuffer.wgsl` and `light_tiles.wgsl`.

// Meters the grid starts before the nearest surface the frame shows: the glow of a torch in front of everything keeps
// the air before its flame.
const FOG_HEADROOM_M: f32 = 2.0;
// The least depth the grid spans, in meters: a flat floor seen from straight above still gets slices of air.
const MIN_FOG_SPAN_M: f32 = 1.0;
// The least sine of the camera's elevation the fog is seen through: a camera looking along the horizon sees through as
// much mist as one 0.6° above it, not through endless mist.
const MIN_VIEW_ELEVATION_SINE: f32 = 0.01;
// Rows of cells whose depth on a level floor a pixel reads the grid in front of, then a slice: the cells it blends
// (its own, its neighbors') stand above the surface there, none reaching below the floor, where the mist thickens
// without end. Rows up the screen reach farther along the view across a floor, by their height over the tangent of
// the camera's elevation.
const FOG_SURFACE_ROWS: f32 = 2.0;
const FOG_SURFACE_EXTRA_SLICES: f32 = 1.0;

// `GpuFogGrid` in `volumetric_fog_pass.rs`.
struct FogGrid {
    // Columns across the screen, rows down it, slices along the view.
    cells: vec3<u32>,
    // The share of a slice this frame's sample points are moved along the view, from 0 to 1.
    jitter: f32,
    // Meters a cell spans across the screen and up it.
    cell_size_m: vec2<f32>,
    // What turns the previous frame's light, exposed by its exposure, into this frame's.
    history_scale: f32,
    // Not 0: the previous frame's cells hold the fog, to blend with.
    has_history: u32,
    // Not 0: the grid is lit this frame and the lighting reads it; 0: the lighting's closed form stands.
    is_enabled: u32,
}

// The nearest and farthest depths the frame shows, as the light culling wrote them (`ShownDepths` in
// `light_culling.wgsl`): the nearest's bits flipped, both 0 when nothing was drawn.
struct ShownDepths {
    nearest_flipped: u32,
    farthest: u32,
}

// The depths the grid spans, as depth buffer values: its first slice starts at `near`, its last ends at `far`.
struct FogSpan {
    near: f32,
    far: f32,
}

// How much the view goes down per meter along it: the sine of the camera's elevation.
fn view_elevation_sine() -> f32 {
    return max(-view.forward.z, MIN_VIEW_ELEVATION_SINE);
}

// The depths the grid spans when the frame shows `shown`: from `FOG_HEADROOM_M` before the nearest surface to the
// farthest, `MIN_FOG_SPAN_M` at least.
fn fog_span(shown: ShownDepths) -> FogSpan {
    let per_meter = view.forward.w;
    let nearest = select(FAR_DEPTH, bitcast<f32>(~shown.nearest_flipped), shown.nearest_flipped != 0u);
    let near = max(nearest - FOG_HEADROOM_M * per_meter, 0.0);
    let far = max(bitcast<f32>(shown.farthest), near + MIN_FOG_SPAN_M * per_meter);
    return FogSpan(near, far);
}

// The depth buffer value at `slice` slices into the grid of `span`: its near end at 0, its far end at `cells.z`.
fn fog_slice_depth(span: FogSpan, slice: f32) -> f32 {
    return mix(span.near, span.far, slice / f32(fog_grid.cells.z));
}

// How many slices into the grid of `span` the depth buffer value `depth` lies.
fn fog_slice_of(span: FogSpan, depth: f32) -> f32 {
    return (depth - span.near) / (span.far - span.near) * f32(fog_grid.cells.z);
}

// Meters a slice of the grid of `span` spans along the view.
fn fog_slice_length_m(span: FogSpan) -> f32 {
    return (span.far - span.near) / (view.forward.w * f32(fog_grid.cells.z));
}

// Slices, along the view, from the surface a pixel shows to where it reads the grid (`FOG_SURFACE_ROWS`), in the grid
// of `span`.
fn fog_surface_slices(span: FogSpan) -> f32 {
    let sine = view_elevation_sine();
    let tangent = sine / sqrt(max(1.0 - sine * sine, MIN_VIEW_ELEVATION_SINE));
    let depth_m = FOG_SURFACE_ROWS * fog_grid.cell_size_m.y / tangent;
    return depth_m / fog_slice_length_m(span) + FOG_SURFACE_EXTRA_SLICES;
}

// Where the point at `uv` of the screen (0 to 1 across it and down it) and of depth buffer value `depth` stands.
fn fog_world_position(uv: vec2<f32>, depth: f32) -> vec3<f32> {
    return world_position(uv, vec2<f32>(1.0), depth);
}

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
