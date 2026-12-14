// The volumetric fog's grid (`volumetric_fog_pass.rs`, ADR 0080): cells aligned with the screen, `cells.x` across it
// and `cells.y` down it, and `cells.z` slices along the view, from a little before the nearest surface the frame shows
// to the farthest. The light culling finds those depths and lists the lights reaching each column of cells
// (`light_culling.wgsl`), the volumetric fog lights the cells (`volumetric_fog.wgsl`), blends them with the previous
// frames' and accumulates them towards the camera (`volumetric_fog_blend.wgsl`), the lighting reads them
// (`lighting.wgsl`). The shader including it declares `fog_grid`, a `FogGrid` uniform. Follows `view.wgsl`.
//
// The grid is anchored to the world, as a stable shadow map is to its texels: the camera being orthographic, its
// cells stand at whole numbers of cells from the world's origin across the screen and down it (`FogGrid::origin`),
// its slices at whole numbers of slices along the view (`FogSpan`). A cell lights the same place as the camera pans,
// and finds its history in one cell of the previous frame's grid: nothing slides over the lights. One column and one
// row more than the screen spans cover it wherever it stands over the cells. A zoom or a turn of the camera changes
// the cells themselves: the grid then slides for as long as it lasts.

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
    // Columns across the grid, rows down it, slices along the view: a column and a row more than the screen spans.
    cells: vec3<u32>,
    // What turns the previous frame's light, exposed by its exposure, into this frame's.
    history_scale: f32,
    // The share of a cell this frame's sample points are moved across it, down it and along the view, from 0 to 1.
    jitter: vec3<f32>,
    // Not 0: the previous frame's cells hold the fog, to blend with.
    has_history: u32,
    // Meters a cell spans across the screen and up it.
    cell_size_m: vec2<f32>,
    // Where the screen's top-left corner stands in the grid, in cells from the grid's: within its first cell.
    origin: vec2<f32>,
    // `origin` at the previous frame.
    previous_origin: vec2<f32>,
    // Not 0: the grid is lit this frame and the lighting reads it; 0: the lighting's closed form stands.
    is_enabled: u32,
}

// The depths the grid spans, as depth buffer values: its first slice starts at `near`, its last ends at `far`. The
// light culling finds them each frame (`anchored_fog_span` in `light_culling.wgsl`) and the passes after it read them.
struct FogSpan {
    near: f32,
    far: f32,
}

// How much the view goes down per meter along it: the sine of the camera's elevation.
fn view_elevation_sine() -> f32 {
    return max(-view.forward.z, MIN_VIEW_ELEVATION_SINE);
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

// Cells the screen spans across and down: the grid's but one each way.
fn fog_screen_cells() -> vec2<f32> {
    return vec2<f32>(fog_grid.cells.xy - 1u);
}

// What the temporal anti-aliasing's jitter moves the frame by, as a share of the screen across it and down it: the
// grid stands where the camera does without it.
fn fog_view_jitter() -> vec2<f32> {
    return view.jitter.xy * vec2<f32>(0.5, -0.5);
}

// Where this frame shows the point `cell` of the grid (cells across it and down it, from its top-left corner), from 0
// to 1 across the screen and down it; beyond for what the grid holds past the screen's edges.
fn fog_screen_position(cell: vec2<f32>) -> vec2<f32> {
    return (cell - fog_grid.origin) / fog_screen_cells() + fog_view_jitter();
}

// Where the point this frame shows at `uv` of the screen (0 to 1 across it and down it) stands in the grid, as a
// share of it across and down: where its textures are read.
fn fog_grid_position(uv: vec2<f32>) -> vec2<f32> {
    let cell = (uv - fog_view_jitter()) * fog_screen_cells() + fog_grid.origin;
    return cell / vec2<f32>(fog_grid.cells.xy);
}

// Where the point `cell` of the grid (cells across it and down it) of depth buffer value `depth` stands in the world.
fn fog_world_position(cell: vec2<f32>, depth: f32) -> vec3<f32> {
    return world_position(fog_screen_position(cell), vec2<f32>(1.0), depth);
}
