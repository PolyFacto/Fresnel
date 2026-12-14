// The volumetric fog (`volumetric_fog_pass.rs`, ADR 0080): each cell of the grid (`fog_grid.wgsl`) lit by the
// ambient light, the directional light and the point, spot and area lights its column lists, kept off where the
// shadow maps say they are hidden; blended with the previous frame's cells; then accumulated towards the camera, for
// the lighting to read. A workgroup per column of cells. Follows `view.wgsl`, `octahedral.wgsl`, `gbuffer.wgsl`,
// `light_tiles.wgsl`, `light_reach.wgsl`, `fog_density.wgsl`, `fog_grid.wgsl`, `shadow_settings.wgsl` and
// `shadow_meshes.wgsl`.
//
// The mist scatters evenly in every direction (Blender's *Principled Volume*, its anisotropy 0): a cell sends towards
// the camera `color × L / 4π` of each meter's light it takes out, `L` the light reaching it from all around. A cell
// holds that light, exposed, times the mist's color, and how much light a meter of it takes out (its mean extinction,
// in closed form along its stretch of the view: `fog_stretch_depth`). Each slice then dims what lies behind it by
// `T = e^−(extinction × length)` and adds its light times `1 − T`: exact for light even through the slice.

@group(2) @binding(0)
var<uniform> lighting: Lighting;
@group(2) @binding(1)
var<storage, read> lights: array<Light>;
@group(2) @binding(2)
var<storage, read> light_shapes: array<LightShape>;
// The columns' lists of lights, laid out as the tiles' (`light_tiles.wgsl`), which the light culling wrote.
@group(2) @binding(3)
var<storage, read> tile_lights: array<u32>;
@group(2) @binding(4)
var<uniform> fog: Fog;
@group(2) @binding(5)
var<uniform> shadow: ShadowSettings;
@group(2) @binding(6)
var<uniform> fog_grid: FogGrid;
// The depths this frame and the previous one show: what the grid spans and spanned.
@group(2) @binding(7)
var<storage, read> shown_depths: ShownDepths;
@group(2) @binding(8)
var<storage, read> previous_depths: ShownDepths;
// The previous frame's cells, read through `linear_sampler`.
@group(2) @binding(9)
var previous_cells: texture_3d<f32>;
@group(2) @binding(10)
var linear_sampler: sampler;
// This frame's cells: their light, exposed, times the mist's color (`rgb`), and their mean extinction per meter (`a`).
@group(2) @binding(11)
var cells: texture_storage_3d<rgba16float, write>;
// What reaches the camera from the grid's near end down to each slice's near end: the light the slices before it
// send (`rgb`), and how much of what lies behind them shows through (`a`).
@group(2) @binding(12)
var accumulated: texture_storage_3d<rgba16float, write>;

// Invocations of a workgroup: each lights the slices of its column of rank `invocation`, `invocation + 64`, ...
const WORKGROUP_SIZE: u32 = 64u;
// The most slices a column holds (`VolumetricFogQuality::MAX_SLICES`): the workgroup keeps its column's cells.
const MAX_SLICES: u32 = 128u;
// The share of this frame's light in the cells, the rest the previous frames': stable under the moving sample points,
// the neighborhood's bounds keeping a moving light from leaving a trail.
const CURRENT_SHARE: f32 = 0.1;
// The most light a cell holds and the most light it takes out per meter, within half floats (their largest is
// 65,504): far beyond what shows, and what lets nothing through a cell.
const MAX_CELL_LIGHT: f32 = 60000.0;
const MAX_CELL_EXTINCTION_PER_M: f32 = 1000.0;
// The share of the largest side of a cell that is the least distance its light is read at from a point or spot
// light: a cell holding a light gets about the mean of its light over the cell, not the infinite light at its center.
const LIGHT_CLEARANCE_SHARE: f32 = 0.5;
// Points of a cell its lights' shadows are looked up at, across the screen in cells from its middle: one per row and
// per column of a 4 × 4 grid over it, so that the cell gets the share of it a light reaches, not its middle's answer.
// Read at its middle, a shadow's edge in the mist stepped from a column of cells to the next, and the steps slid
// across the scene as the camera moved. Along the view, the taps share the slice evenly from the frame's jitter on.
const SHADOW_TAPS: u32 = 4u;
const SHADOW_TAP_SPREAD = array<vec2<f32>, SHADOW_TAPS>(
    vec2<f32>(-0.375, -0.125),
    vec2<f32>(0.125, -0.375),
    vec2<f32>(0.375, 0.125),
    vec2<f32>(-0.125, 0.375),
);

// This frame's cells of the column, then blended with the previous frames'.
var<workgroup> current: array<vec4<f32>, MAX_SLICES>;
var<workgroup> blended: array<vec4<f32>, MAX_SLICES>;

// The points of a cell its lights' shadows are looked up at (`SHADOW_TAP_SPREAD`).
struct ShadowTaps {
    points: array<vec3<f32>, SHADOW_TAPS>,
}

// How much of the light of the shadow channel `channel` reaches the cell of `taps`, from `to_light`: the mean of its
// shadow map's answers there, as much as the channel's shadows show; 1 for `NO_SHADOW`, and where no map was drawn.
fn air_visibility(channel: u32, taps: ShadowTaps, to_light: vec3<f32>) -> f32 {
    if channel == NO_SHADOW {
        return 1.0;
    }
    var lit = 0.0;
    for (var tap = 0u; tap < SHADOW_TAPS; tap += 1u) {
        lit += mesh_visibility(channel, taps.points[tap], vec3<f32>(0.0), to_light);
    }
    return mix(1.0, lit / f32(SHADOW_TAPS), shadow.strengths[channel]);
}

// The solid angle the triangle of corners `a`, `b`, `c` (from the point seeing it) covers (Van Oosterom and Strackee,
// 1983).
fn triangle_solid_angle(a: vec3<f32>, b: vec3<f32>, c: vec3<f32>) -> f32 {
    let la = length(a);
    let lb = length(b);
    let lc = length(c);
    let across = abs(dot(a, cross(b, c)));
    let along = la * lb * lc + dot(a, b) * lc + dot(a, c) * lb + dot(b, c) * la;
    return 2.0 * atan2(across, along);
}

// The light from all around `point` the area `light` of `shape` brings, integrated over its directions: its
// luminance times the solid angle it covers there, faded from its nearest point and kept off what its center is
// hidden from at `taps`.
fn area_light_in_air(point: vec3<f32>, taps: ShadowTaps, light: Light, shape: LightShape) -> vec3<f32> {
    let distance_squared = area_light_distance_squared(point, light, shape);
    let range_squared = light.range_m * light.range_m;
    if distance_squared < 0.0 || distance_squared >= range_squared {
        return vec3<f32>(0.0);
    }
    let center = light.position - point;
    let width = shape.first.xyz;
    let height = shape.second.xyz;
    let a = center - width - height;
    let b = center + width - height;
    let c = center + width + height;
    let d = center - width + height;
    let solid_angle = triangle_solid_angle(a, b, c) + triangle_solid_angle(a, c, d);
    let visibility = air_visibility(light_shadow_channel(light), taps, normalize(center));
    return area_light_luminance(light, shape) * (solid_angle * range_fade(distance_squared, range_squared) * visibility);
}

// The light from all around `point` the light of index `index` brings, integrated over its directions: a point or
// spot light's illuminance there, read no nearer than `clearance_squared` (square meters), or an area light's; its
// shadows looked up at `taps`.
fn light_in_air(point: vec3<f32>, taps: ShadowTaps, index: u32, clearance_squared: f32) -> vec3<f32> {
    let light = lights[index];
    let kind = light_kind(light);
    if kind == LIGHT_AREA {
        return area_light_in_air(point, taps, light, light_shapes[index]);
    }
    let to_light = light.position - point;
    let distance_squared = dot(to_light, to_light);
    let range_squared = light.range_m * light.range_m;
    if distance_squared >= range_squared {
        return vec3<f32>(0.0);
    }
    let near_squared = max(distance_squared, clearance_squared);
    let direction = to_light * inverseSqrt(near_squared);
    var cone = 1.0;
    if kind == LIGHT_SPOT {
        cone = spot_cone(light_shapes[index], direction);
        if cone <= 0.0 {
            return vec3<f32>(0.0);
        }
    }
    let visibility = air_visibility(light_shadow_channel(light), taps, direction);
    let fade = range_fade(distance_squared, range_squared);
    return light.intensity_cd * (fade * cone * visibility) / near_squared;
}

// The light `point` of the air scatters towards the camera per unit of what the mist there scatters: the ambient
// light's, then the directional light's and those of the lights the column's list at `list` holds, an even quarter
// of each over the sphere; `taps` and `clearance_squared` as `light_in_air`.
fn air_radiance(point: vec3<f32>, taps: ShadowTaps, list: u32, clearance_squared: f32) -> vec3<f32> {
    let sun_direction = lighting.sun_direction.xyz;
    let sun_visibility = air_visibility(lighting.sun_shadow_channel, taps, sun_direction);
    var around = lighting.sun_illuminance.rgb * sun_visibility;
    let count = min(tile_light_count(list), lighting.max_lights_per_tile);
    for (var rank = 0u; rank < count; rank += 1u) {
        around += light_in_air(point, taps, tile_light(list, rank), clearance_squared);
    }
    return mist_ambient_radiance() + around * ISOTROPIC_PHASE;
}

// Where the shadows of the cell `slice` of the column `column` of the grid of `span` are looked up this frame
// (`SHADOW_TAP_SPREAD`).
fn shadow_taps(column: vec2<u32>, slice: u32, span: FogSpan) -> ShadowTaps {
    var taps: ShadowTaps;
    for (var tap = 0u; tap < SHADOW_TAPS; tap += 1u) {
        let uv = (vec2<f32>(column) + 0.5 + SHADOW_TAP_SPREAD[tap]) / vec2<f32>(fog_grid.cells.xy);
        let along = fract(fog_grid.jitter + f32(tap) / f32(SHADOW_TAPS));
        taps.points[tap] = fog_world_position(uv, fog_slice_depth(span, f32(slice) + along));
    }
    return taps;
}

// The cell `slice` of the column `column` of the grid of `span`, this frame: its light, exposed, times the mist's
// color, read at a point moved along the view by the frame's jitter, its shadows across the cell (`shadow_taps`);
// and its mean extinction over its stretch of the column's middle line, from the fog's values at that point.
fn light_cell(column: vec2<u32>, slice: u32, span: FogSpan) -> vec4<f32> {
    let uv = (vec2<f32>(column) + 0.5) / vec2<f32>(fog_grid.cells.xy);
    let point = fog_world_position(uv, fog_slice_depth(span, f32(slice) + fog_grid.jitter));
    let values = fog_at(point);
    let near_end = fog_world_position(uv, fog_slice_depth(span, f32(slice)));
    let far_end = fog_world_position(uv, fog_slice_depth(span, f32(slice + 1u)));
    let length_m = fog_slice_length_m(span);
    let depth = fog_stretch_depth(values, far_end.z, near_end.z - far_end.z, length_m);
    let extinction = min(depth / length_m, MAX_CELL_EXTINCTION_PER_M);
    let clearance = LIGHT_CLEARANCE_SHARE * max(max(fog_grid.cell_size_m.x, fog_grid.cell_size_m.y), length_m);
    let taps = shadow_taps(column, slice, span);
    let radiance = air_radiance(point, taps, fog_column_list(column), clearance * clearance);
    let light = min(values.color * radiance * lighting.exposure, vec3<f32>(MAX_CELL_LIGHT));
    return vec4<f32>(light, extinction);
}

// What the previous frames held at the middle of the cell `slice` of the column `column` of the grid of `span`,
// found where it stood in the previous frame's grid, its light brought to this frame's exposure; `current` where the
// previous grid did not hold it.
fn previous_cell(column: vec2<u32>, slice: u32, span: FogSpan, current: vec4<f32>) -> vec4<f32> {
    let previous_span = fog_span(previous_depths);
    if fog_grid.has_history == 0u || previous_depths.nearest_flipped == 0u {
        return current;
    }
    let uv = (vec2<f32>(column) + 0.5) / vec2<f32>(fog_grid.cells.xy);
    let middle = fog_world_position(uv, fog_slice_depth(span, f32(slice) + 0.5));
    let clip = view.previous_view_projection * vec4<f32>(middle, 1.0);
    let seen = clip.xyz / clip.w;
    let where_then = vec3<f32>(
        seen.x * 0.5 + 0.5,
        0.5 - seen.y * 0.5,
        fog_slice_of(previous_span, seen.z) / f32(fog_grid.cells.z),
    );
    if any(where_then < vec3<f32>(0.0)) || any(where_then > vec3<f32>(1.0)) {
        return current;
    }
    let previous = textureSampleLevel(previous_cells, linear_sampler, where_then, 0.0);
    return vec4<f32>(previous.rgb * fog_grid.history_scale, previous.a);
}

// The cell `slice` of the column: the previous frames' kept within what this frame finds at it and at the slices on
// either side, then this frame's share added.
fn blend_cell(column: vec2<u32>, slice: u32, span: FogSpan) -> vec4<f32> {
    let last = fog_grid.cells.z - 1u;
    let here = current[slice];
    let before = current[select(slice - 1u, 0u, slice == 0u)];
    let after = current[min(slice + 1u, last)];
    let low = min(here, min(before, after));
    let high = max(here, max(before, after));
    let previous = clamp(previous_cell(column, slice, span, here), low, high);
    return mix(previous, here, CURRENT_SHARE);
}

@compute @workgroup_size(WORKGROUP_SIZE)
fn light_cells(
    @builtin(workgroup_id) workgroup: vec3<u32>,
    @builtin(local_invocation_index) invocation: u32,
) {
    let column = workgroup.xy;
    let slices = min(fog_grid.cells.z, MAX_SLICES);
    let span = fog_span(shown_depths);
    for (var slice = invocation; slice < slices; slice += WORKGROUP_SIZE) {
        current[slice] = light_cell(column, slice, span);
    }
    workgroupBarrier();
    for (var slice = invocation; slice < slices; slice += WORKGROUP_SIZE) {
        let cell = blend_cell(column, slice, span);
        blended[slice] = cell;
        textureStore(cells, vec3<u32>(column, slice), cell);
    }
    workgroupBarrier();
    if invocation != 0u {
        return;
    }
    let length_m = fog_slice_length_m(span);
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
