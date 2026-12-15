// The volumetric fog's cells, lit (`volumetric_fog_pass.rs`, ADR 0080): each cell of the grid (`fog_grid.wgsl`) lit by
// the ambient light of its place (ADR 0084), the directional light and the point, spot and area lights its column
// lists, kept off where the shadow maps say they are hidden. `volumetric_fog_blend.wgsl` then blends the cells with
// the previous frames' and accumulates them towards the camera, for the lighting to read. A workgroup per column of
// cells. Follows `view.wgsl`,
// `octahedral.wgsl`, `gbuffer.wgsl`, `light_records.wgsl`, `light_tiles.wgsl`, `light_reach.wgsl`,
// `volume_shape.wgsl`, `fog_density.wgsl`, `ambient_light.wgsl`, `fog_grid.wgsl`, `fog_light.wgsl`,
// `shadow_settings.wgsl` and `shadow_meshes.wgsl`.
//
// The mist scatters evenly in every direction (Blender's *Principled Volume*, its anisotropy 0): a cell sends towards
// the camera `color × L / 4π` of each meter's light it takes out, `L` the light reaching it from all around. A cell
// holds that light, exposed, times the mist's color, and how much light a meter of it takes out (its mean extinction,
// in closed form along its stretch of the view: `fog_stretch_depth`).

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
// The depths the grid spans this frame, which the light culling found.
@group(2) @binding(7)
var<storage, read> fog_span: FogSpan;
// This frame's cells: their light, exposed, times the mist's color (`rgb`), and their mean extinction per meter (`a`).
@group(2) @binding(8)
var lit_cells: texture_storage_3d<rgba16float, write>;
// The noise breaking the fog up, and its sampler, repeating it (`fog_density.wgsl`).
@group(2) @binding(9)
var fog_noise: texture_3d<f32>;
@group(2) @binding(10)
var fog_noise_sampler: sampler;
// The frame's ambient light: the scene's and the volumes carrying one in view (`ambient_light.wgsl`).
@group(2) @binding(11)
var<uniform> ambient: Ambient;

// Invocations of a workgroup: each lights the slices of its column of rank `invocation`, `invocation + 64`, ...
const WORKGROUP_SIZE: u32 = 64u;
// The most light a cell holds and the most light it takes out per meter, within half floats (their largest is
// 65,504): far beyond what shows, and what lets nothing through a cell.
const MAX_CELL_LIGHT: f32 = 60000.0;
const MAX_CELL_EXTINCTION_PER_M: f32 = 1000.0;
// The share of the largest side of a cell that is the least distance its light is read at from a point or spot
// light: a cell holding a light gets about the mean of its light over the cell, not the infinite light at its center.
const LIGHT_CLEARANCE_SHARE: f32 = 0.5;
// Points of a cell its light is read at, as shares of it across, down and along the view before the frame's jitter
// moves them (`FogGrid::jitter`): one per row and per column of a 4 × 4 grid over it, and per quarter of its slice.
// The cell gets the share of it each light reaches (a spot's cone, a shadow), not one point's answer: read at one
// point, a cone's or a shadow's edge in the mist stepped from a column of cells to the next.
const CELL_SAMPLES: u32 = 4u;
const SAMPLE_SPREAD = array<vec3<f32>, CELL_SAMPLES>(
    vec3<f32>(0.125, 0.375, 0.0),
    vec3<f32>(0.625, 0.125, 0.25),
    vec3<f32>(0.875, 0.625, 0.5),
    vec3<f32>(0.375, 0.875, 0.75),
);

// The points of a cell its light is read at (`SAMPLE_SPREAD`).
struct CellPoints {
    points: array<vec3<f32>, CELL_SAMPLES>,
}

// How much of the light of the shadow slot `slot` reaches `point` of the air, from `to_light`: its shadow map's
// answer there; 1 for `NO_SHADOW`, and where no map was drawn.
fn air_visibility(slot: u32, point: vec3<f32>, to_light: vec3<f32>) -> f32 {
    if slot == NO_SHADOW {
        return 1.0;
    }
    return mesh_visibility(slot, point, vec3<f32>(0.0), to_light);
}

// The light from all around `point` the area `light` of `shape` brings (`area_light_around`), kept off what its
// center is hidden from there.
fn area_light_in_air(point: vec3<f32>, light: Light, shape: LightShape) -> vec3<f32> {
    let around = area_light_around(point, light, shape);
    if all(around == vec3<f32>(0.0)) {
        return around;
    }
    let to_center = normalize(light.position - point);
    return around * air_visibility(light_shadow_slot(light), point, to_center);
}

// The light from all around `point` the point or spot `light` of `shape` brings, integrated over its directions,
// kept off what its shadow map hides: its illuminance there, read no nearer than `clearance_squared` (square meters).
fn point_light_in_air(point: vec3<f32>, light: Light, shape: LightShape, clearance_squared: f32) -> vec3<f32> {
    let to_light = light.position - point;
    let distance_squared = dot(to_light, to_light);
    let range_squared = light.range_m * light.range_m;
    if distance_squared >= range_squared {
        return vec3<f32>(0.0);
    }
    let near_squared = max(distance_squared, clearance_squared);
    let direction = to_light * inverseSqrt(near_squared);
    var cone = 1.0;
    if light_kind(light) == LIGHT_SPOT {
        cone = spot_cone(shape, direction);
        if cone <= 0.0 {
            return vec3<f32>(0.0);
        }
    }
    let visibility = air_visibility(light_shadow_slot(light), point, direction);
    let fade = range_fade(distance_squared, range_squared);
    return light.intensity_cd * (fade * cone * visibility) / near_squared;
}

// The light from all around the cell of `cell` the light of index `index` brings: the mean of what reaches its
// points; `clearance_squared` as `point_light_in_air`.
fn light_in_cell(cell: CellPoints, index: u32, clearance_squared: f32) -> vec3<f32> {
    let light = lights[index];
    let shape = light_shapes[index];
    let is_area = light_kind(light) == LIGHT_AREA;
    var around = vec3<f32>(0.0);
    for (var sample = 0u; sample < CELL_SAMPLES; sample += 1u) {
        let point = cell.points[sample];
        if is_area {
            around += area_light_in_air(point, light, shape);
        } else {
            around += point_light_in_air(point, light, shape, clearance_squared);
        }
    }
    return around / f32(CELL_SAMPLES);
}

// The light the cell of `cell` scatters towards the camera per unit of what the mist there scatters: that of the
// ambient light `around` it, then the directional light's and those of the lights the column's list at `list` holds,
// an even quarter of each over the sphere; `clearance_squared` as `point_light_in_air`.
fn cell_radiance(cell: CellPoints, around: AmbientLight, list: u32, clearance_squared: f32) -> vec3<f32> {
    var sun_visibility = 0.0;
    for (var sample = 0u; sample < CELL_SAMPLES; sample += 1u) {
        sun_visibility += air_visibility(lighting.sun_shadow_slot, cell.points[sample], lighting.sun_direction.xyz);
    }
    var lit = lighting.sun_illuminance.rgb * (sun_visibility / f32(CELL_SAMPLES));
    let count = min(tile_light_count(list), lighting.max_lights_per_tile);
    for (var rank = 0u; rank < count; rank += 1u) {
        lit += light_in_cell(cell, tile_light(list, rank), clearance_squared);
    }
    return mist_ambient_radiance(around) + lit * ISOTROPIC_PHASE;
}

// Where the point at the shares `within` of the cell `slice` of the column `column` (across it, down it and along
// the view) stands in the world.
fn cell_point(column: vec2<u32>, slice: u32, within: vec3<f32>) -> vec3<f32> {
    return fog_world_position(vec2<f32>(column) + within.xy, fog_slice_depth(fog_span, f32(slice) + within.z));
}

// The cell `slice` of the column `column`, this frame: its light, exposed, times the mist's color, the mean of what
// reaches its `SAMPLE_SPREAD` points, moved by the frame's jitter, and of the ambient light of one point of it, the
// jitter's; and its mean extinction over its stretch of the view, from the fog's values at that point.
fn light_cell(column: vec2<u32>, slice: u32) -> vec4<f32> {
    let jitter = fog_grid.jitter;
    let at = cell_point(column, slice, jitter);
    let values = fog_at(at);
    let near_end = cell_point(column, slice, vec3<f32>(jitter.xy, 0.0));
    let far_end = cell_point(column, slice, vec3<f32>(jitter.xy, 1.0));
    let length_m = fog_slice_length_m(fog_span);
    let depth = fog_stretch_depth(values, far_end.z, near_end.z - far_end.z, length_m);
    let extinction = min(depth / length_m, MAX_CELL_EXTINCTION_PER_M);
    let clearance = LIGHT_CLEARANCE_SHARE * max(max(fog_grid.cell_size_m.x, fog_grid.cell_size_m.y), length_m);
    var cell: CellPoints;
    for (var sample = 0u; sample < CELL_SAMPLES; sample += 1u) {
        cell.points[sample] = cell_point(column, slice, fract(SAMPLE_SPREAD[sample] + jitter));
    }
    let radiance = cell_radiance(cell, ambient_at(at), fog_column_list(column), clearance * clearance);
    let light = min(values.color * radiance * lighting.exposure, vec3<f32>(MAX_CELL_LIGHT));
    return vec4<f32>(light, extinction);
}

@compute @workgroup_size(WORKGROUP_SIZE)
fn light_cells(
    @builtin(workgroup_id) workgroup: vec3<u32>,
    @builtin(local_invocation_index) invocation: u32,
) {
    let column = workgroup.xy;
    for (var slice = invocation; slice < fog_grid.cells.z; slice += WORKGROUP_SIZE) {
        textureStore(lit_cells, vec3<u32>(column, slice), light_cell(column, slice));
    }
}
