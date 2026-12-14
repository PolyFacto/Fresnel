// The volumetric fog's cells, blended and accumulated (`volumetric_fog_pass.rs`, ADR 0080): each cell this frame lit
// (`volumetric_fog.wgsl`) blended with the previous frames', found where it stood in their grid; then the slices
// accumulated towards the camera, for the lighting to read. A workgroup per column of cells. Follows `view.wgsl`
// and `fog_grid.wgsl`.
//
// Each slice dims what lies behind it by `T = e^−(extinction × length)` and adds its light times `1 − T`: exact for
// light even through the slice.

@group(1) @binding(0)
var<uniform> fog_grid: FogGrid;
// The depths the grid spans this frame, and spanned at the previous one.
@group(1) @binding(1)
var<storage, read> fog_span: FogSpan;
@group(1) @binding(2)
var<storage, read> previous_span: FogSpan;
// This frame's cells as lit: their light, exposed, times the mist's color (`rgb`), and their mean extinction per
// meter (`a`).
@group(1) @binding(3)
var lit_cells: texture_3d<f32>;
// The previous frame's cells, read through `linear_sampler`.
@group(1) @binding(4)
var previous_cells: texture_3d<f32>;
@group(1) @binding(5)
var linear_sampler: sampler;
// This frame's cells, blended with the previous frames': what the next frame reads.
@group(1) @binding(6)
var cells: texture_storage_3d<rgba16float, write>;
// What reaches the camera from the grid's near end down to each slice's near end: the light the slices before it
// send (`rgb`), and how much of what lies behind them shows through (`a`).
@group(1) @binding(7)
var accumulated: texture_storage_3d<rgba16float, write>;

// Invocations of a workgroup: each blends the slices of its column of rank `invocation`, `invocation + 64`, ...
const WORKGROUP_SIZE: u32 = 64u;
// The most slices a column holds (`VolumetricFogQuality::MAX_SLICES`): the workgroup keeps its column's cells.
const MAX_SLICES: u32 = 128u;
// The share of this frame's light in the cells, the rest the previous frames': stable under the moving sample points,
// the neighborhood's bounds keeping a moving light from leaving a trail.
const CURRENT_SHARE: f32 = 0.1;

// The columns next to a column whose cells bound its history: across the screen and down it.
const NEIGHBORS: u32 = 4u;
const NEIGHBOR_STEPS = array<vec2<i32>, NEIGHBORS>(
    vec2<i32>(-1, 0),
    vec2<i32>(1, 0),
    vec2<i32>(0, -1),
    vec2<i32>(0, 1),
);

// The least and the most this frame finds at each slice of the column and of the columns next to it.
var<workgroup> least: array<vec4<f32>, MAX_SLICES>;
var<workgroup> most: array<vec4<f32>, MAX_SLICES>;
// The column's cells: as this frame lit them, then blended with the previous frames'.
var<workgroup> blended: array<vec4<f32>, MAX_SLICES>;

// Takes what this frame finds at the slice `slice` of the column `column` and of the columns next to it
// (`NEIGHBOR_STEPS`), those the grid holds, into `least` and `most`; returns what it finds at the column's.
fn bound_slice(column: vec2<u32>, slice: u32) -> vec4<f32> {
    let last = vec2<i32>(fog_grid.cells.xy) - 1;
    let here = textureLoad(lit_cells, vec3<u32>(column, slice), 0);
    var low = here;
    var high = here;
    for (var neighbor = 0u; neighbor < NEIGHBORS; neighbor += 1u) {
        let at = clamp(vec2<i32>(column) + NEIGHBOR_STEPS[neighbor], vec2<i32>(0), last);
        let cell = textureLoad(lit_cells, vec3<i32>(at, i32(slice)), 0);
        low = min(low, cell);
        high = max(high, cell);
    }
    least[slice] = low;
    most[slice] = high;
    return here;
}

// What the previous frames held at the middle of the cell `slice` of the column `column`, found where it stood in
// the previous frame's grid, its light brought to this frame's exposure; `current` where the previous grid did not
// hold it.
fn previous_cell(column: vec2<u32>, slice: u32, current: vec4<f32>) -> vec4<f32> {
    if fog_grid.has_history == 0u {
        return current;
    }
    let middle = fog_world_position(vec2<f32>(column) + 0.5, fog_slice_depth(fog_span, f32(slice) + 0.5));
    let clip = view.previous_view_projection * vec4<f32>(middle, 1.0);
    let seen = clip.xyz / clip.w;
    let shown_at = vec2<f32>(seen.x * 0.5 + 0.5, 0.5 - seen.y * 0.5);
    let cells = vec3<f32>(fog_grid.cells);
    let where_then = vec3<f32>(
        shown_at * fog_screen_cells() + fog_grid.previous_origin,
        fog_slice_of(previous_span, seen.z),
    ) / cells;
    if any(where_then < vec3<f32>(0.0)) || any(where_then > vec3<f32>(1.0)) {
        return current;
    }
    let previous = textureSampleLevel(previous_cells, linear_sampler, where_then, 0.0);
    return vec4<f32>(previous.rgb * fog_grid.history_scale, previous.a);
}

// The cell `slice` of the column `column`: the previous frames' kept within what this frame finds at it, at the cells
// next to it across the screen and down it, and at theirs and its own along the view; then this frame's share added.
// The grid standing still in the world, the history of a cell is that cell's: the bounds only keep a moving light
// from leaving a trail. Around it and not at it alone: this frame's sample points are few, and a cell on the edge of
// a spot's cone, lit one frame and not the next, would drop its history every other frame.
fn blend_cell(column: vec2<u32>, slice: u32) -> vec4<f32> {
    let before = select(slice - 1u, 0u, slice == 0u);
    let after = min(slice + 1u, fog_grid.cells.z - 1u);
    let low = min(least[slice], min(least[before], least[after]));
    let high = max(most[slice], max(most[before], most[after]));
    let here = blended[slice];
    let previous = clamp(previous_cell(column, slice, here), low, high);
    return mix(previous, here, CURRENT_SHARE);
}

@compute @workgroup_size(WORKGROUP_SIZE)
fn blend_cells(
    @builtin(workgroup_id) workgroup: vec3<u32>,
    @builtin(local_invocation_index) invocation: u32,
) {
    let column = workgroup.xy;
    let slices = min(fog_grid.cells.z, MAX_SLICES);
    for (var slice = invocation; slice < slices; slice += WORKGROUP_SIZE) {
        blended[slice] = bound_slice(column, slice);
    }
    workgroupBarrier();
    for (var slice = invocation; slice < slices; slice += WORKGROUP_SIZE) {
        // Each invocation reads its own slices' cells as lit, then writes them blended: no other reads them between.
        let cell = blend_cell(column, slice);
        blended[slice] = cell;
        textureStore(cells, vec3<u32>(column, slice), cell);
    }
    workgroupBarrier();
    if invocation != 0u {
        return;
    }
    let length_m = fog_slice_length_m(fog_span);
    var light = vec3<f32>(0.0);
    var transmittance = 1.0;
    for (var slice = 0u; slice < slices; slice += 1u) {
        textureStore(accumulated, vec3<u32>(column, slice), vec4<f32>(light, transmittance));
        let cell = blended[slice];
        let through = exp(-cell.a * length_m);
        light += transmittance * cell.rgb * (1.0 - through);
        transmittance *= through;
    }
}
