// Tiled light culling (`light_culling_pass.rs`, ADR 0044, ADR 0079): for each tile of the screen, the lights whose
// bounding sphere touches what the tile shows, listed in `tile_lights` in their order in `lights`
// (the brightest first), so that the lighting adds the same lights in the same order as without culling; and the
// nearest and farthest depths the frame shows, which the volumetric fog's grid spans (`fog_grid.wgsl`). A second entry
// point anchors the grid's span to the world, for the passes after it, and lists, for each column of the grid's
// cells, the lights reaching it, the same way. Follows `view.wgsl`, `octahedral.wgsl`, `gbuffer.wgsl`,
// `light_tiles.wgsl`, `light_reach.wgsl`, `fog_grid.wgsl` and `fog_light.wgsl`.
//
// The camera is orthographic: what a tile shows, between its nearest and farthest depths, is a box aligned with
// the view. A light reaches the tile when its bounding sphere touches that box: an exact test of the sphere. An area
// light, lit on one side, also leaves out the boxes lying wholly behind its rectangle.

@group(2) @binding(0)
var<uniform> lighting: Lighting;
// The bounding sphere of each light (`LightEntry::culled_sphere` in `light_list.rs`): its center, and its radius in
// `w`, negative for an area light, whose shape is then read.
@group(2) @binding(1)
var<storage, read> light_spheres: array<vec4<f32>>;
@group(2) @binding(2)
var<storage, read> light_shapes: array<LightShape>;
@group(2) @binding(3)
var<storage, read_write> tile_lights: array<u32>;

// What the frame's culling found, read back by the CPU (`CullingStats` in `light_culling_pass.rs`).
struct CullingStats {
    // Tiles touched by more lights than they list.
    full_tiles: atomic<u32>,
    // The most lights touching a tile.
    most_lights: atomic<u32>,
    // Columns of the volumetric fog's cells reached by more lights than they list.
    full_fog_columns: atomic<u32>,
    // The most lights reaching a column of the volumetric fog's cells.
    most_fog_column_lights: atomic<u32>,
}

@group(2) @binding(4)
var<storage, read_write> stats: CullingStats;

// The nearest and farthest depths the frame shows, gathered from every tile's: the nearest's bits flipped, both 0
// when nothing was drawn.
struct ShownDepthsFound {
    nearest_flipped: atomic<u32>,
    farthest: atomic<u32>,
}

// `ShownDepthsFound` as read.
struct ShownDepths {
    nearest_flipped: u32,
    farthest: u32,
}

@group(2) @binding(5)
var<storage, read_write> shown_depths: ShownDepthsFound;
// The volumetric fog's grid, which `cull_fog_columns` lists the lights of, and the depths it spans, which it writes
// for the passes after it.
@group(2) @binding(6)
var<uniform> fog_grid: FogGrid;
@group(2) @binding(7)
var<storage, read_write> fog_span: FogSpan;

// Pixels along each side of a tile (`LIGHT_TILE_SIZE`): a multiple of `WORKGROUP_SIDE`.
override TILE_SIZE: u32;
// Invocations along each side of a workgroup: 256 in all, WebGPU's default limit per workgroup. Each reads the
// depth of `TILE_SIZE / WORKGROUP_SIDE` pixels along each side of the tile, and tests a light of each batch.
const WORKGROUP_SIDE: u32 = 16u;

// Bits of a word of the visibility masks.
const BITS_PER_WORD: u32 = 32u;
// Words of a visibility mask: a bit per invocation, 256 at most.
const MASK_WORDS: u32 = 8u;
// Meters added to the lights' range: covers rounding between this pass's boxes and the positions the lighting
// rebuilds, so that no light reaching a pixel is left out. Its light there is a few billionths of its peak.
const RANGE_MARGIN_M: f32 = 0.001;
// Meters the volumetric fog's grid starts before the nearest surface the frame shows: the glow of a torch in front
// of everything keeps the air before its flame.
const FOG_HEADROOM_M: f32 = 2.0;
// The least depth the grid spans, in meters: a flat floor seen from straight above still gets slices of air.
const MIN_FOG_SPAN_M: f32 = 1.0;
// Lengths a slice of the grid takes per doubling: the length is the least of them spanning what the frame shows, so
// that it stays the same, and the slices in place, while what shows changes little; up to a fifth of the slices are
// spent beyond what shows.
const FOG_SLICE_LENGTHS_PER_OCTAVE: f32 = 4.0;

// The tile's nearest depth, its bits flipped so that the largest is the nearest (the bits of a positive float
// grow with it), and its farthest: both 0, their starting value, when the tile shows nothing.
var<workgroup> nearest_flipped: atomic<u32>;
var<workgroup> farthest: atomic<u32>;
// The tile's nearest and farthest depths, `FAR_DEPTH` when it shows nothing.
var<workgroup> depth_bounds: vec2<f32>;
// Which invocations' lights touch the tile, for the batch being listed: two masks, used in turn, so that one is
// cleared while the other is read.
var<workgroup> touching: array<array<atomic<u32>, MASK_WORDS>, 2>;
// The depths the frame shows, as the column's workgroup read them (`cull_fog_columns`).
var<workgroup> column_shown_depths: ShownDepths;

// A box of the view: along the screen's right, its up, and into it, meters.
struct ViewBox {
    low: vec3<f32>,
    high: vec3<f32>,
}

// Where `point` stands along the screen's right, its up, and into it, meters.
fn in_view(point: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(dot(point, view.right.xyz), dot(point, view.up.xyz), dot(point, view.forward.xyz));
}

// What the screen shows from `low` to `high` (0 to 1 across it and down it) between the depths `bounds`.
fn view_box(low: vec2<f32>, high: vec2<f32>, bounds: vec2<f32>) -> ViewBox {
    let a = in_view(world_position(low, vec2<f32>(1.0), bounds.x));
    let b = in_view(world_position(high, vec2<f32>(1.0), bounds.y));
    return ViewBox(min(a, b), max(a, b));
}

// Whether the light of index `index` reaches into `box`: its bounding sphere touches it, and for an area light, the
// box does not lie wholly behind its lit side.
fn touches(index: u32, box: ViewBox) -> bool {
    let sphere = light_spheres[index];
    let center = in_view(sphere.xyz);
    let outside = max(box.low - center, vec3<f32>(0.0)) + max(center - box.high, vec3<f32>(0.0));
    let reach = abs(sphere.w) + RANGE_MARGIN_M;
    if dot(outside, outside) >= reach * reach {
        return false;
    }
    return sphere.w >= 0.0 || is_in_front(light_shapes[index], center, box);
}

// Whether part of `box` lies in front of the lit side of the area light of `shape` centered on `center` (in the
// view): its corner farthest along the side's normal.
fn is_in_front(shape: LightShape, center: vec3<f32>, box: ViewBox) -> bool {
    let lit_side = in_view(cross(shape.first.xyz, shape.second.xyz));
    let farthest = select(box.low, box.high, lit_side > vec3<f32>(0.0));
    return dot(farthest - center, lit_side) > -RANGE_MARGIN_M * length(lit_side);
}

// Lists into the list at `list` the lights touching `box`, by batches of an invocation per light; returns how many
// touch it. Every invocation of the workgroup calls it, and returns the same count.
fn list_lights(box: ViewBox, list: u32, invocation: u32) -> u32 {
    let threads = WORKGROUP_SIDE * WORKGROUP_SIDE;
    let word = invocation / BITS_PER_WORD;
    let bit = 1u << (invocation % BITS_PER_WORD);
    var count = 0u;
    var mask = 0u;
    for (var first = 0u; first < lighting.light_count; first += threads) {
        // The other mask was read before the previous batch's last barrier.
        if invocation < MASK_WORDS {
            atomicStore(&touching[1u - mask][invocation], 0u);
        }
        let index = first + invocation;
        let is_touching = index < lighting.light_count && touches(index, box);
        if is_touching {
            atomicOr(&touching[mask][word], bit);
        }
        workgroupBarrier();
        // The light's rank among those of the batch touching the tile: lights keep their order.
        var before = countOneBits(atomicLoad(&touching[mask][word]) & (bit - 1u));
        var batch = 0u;
        for (var other = 0u; other < MASK_WORDS; other += 1u) {
            let bits = countOneBits(atomicLoad(&touching[mask][other]));
            batch += bits;
            before += select(0u, bits, other < word);
        }
        let rank = count + before;
        if is_touching && rank < lighting.max_lights_per_tile {
            tile_lights[list + 1u + rank] = index;
        }
        count += batch;
        mask = 1u - mask;
        workgroupBarrier();
    }
    return count;
}

// The depths the volumetric fog's grid spans when the frame shows `shown`: from `FOG_HEADROOM_M` before the nearest
// surface to the farthest, `MIN_FOG_SPAN_M` at least, in slices anchored to the world: of a length kept from frame to
// frame (`FOG_SLICE_LENGTHS_PER_OCTAVE`), each starting a whole number of them from the world's origin along the
// view, one of them spent on reaching back to such a start. A grid of one slice has none to spend: it spans what
// shows, unanchored.
fn anchored_fog_span(shown: ShownDepths) -> FogSpan {
    let per_meter = view.forward.w;
    let nearest = select(FAR_DEPTH, bitcast<f32>(~shown.nearest_flipped), shown.nearest_flipped != 0u);
    let near = max(nearest - FOG_HEADROOM_M * per_meter, 0.0);
    let far = max(bitcast<f32>(shown.farthest), near + MIN_FOG_SPAN_M * per_meter);
    let slices = f32(fog_grid.cells.z);
    if fog_grid.cells.z < 2u {
        return FogSpan(near, far);
    }
    let needed_m = (far - near) / (per_meter * (slices - 1.0));
    let step = ceil(log2(needed_m) * FOG_SLICE_LENGTHS_PER_OCTAVE);
    let length = exp2(step / FOG_SLICE_LENGTHS_PER_OCTAVE) * per_meter;
    // The camera is orthographic: the origin's depth is the depth of the whole plane through it facing the camera.
    let origin = (view.view_projection * vec4<f32>(0.0, 0.0, 0.0, 1.0)).z;
    let start = origin + floor((near - origin) / length) * length;
    return FogSpan(start, start + slices * length);
}

// Takes the depth of the pixels of the tile at `low` the invocation `local` reads into the tile's bounds.
fn bound_depths(low: vec2<u32>, local: vec2<u32>) {
    let size = textureDimensions(depth_target);
    let steps = TILE_SIZE / WORKGROUP_SIDE;
    for (var row = 0u; row < steps; row += 1u) {
        for (var column = 0u; column < steps; column += 1u) {
            let pixel = low + local + vec2<u32>(column, row) * WORKGROUP_SIDE;
            if all(pixel < size) {
                let depth = load_depth(vec2<i32>(pixel));
                if depth < FAR_DEPTH {
                    atomicMax(&nearest_flipped, ~bitcast<u32>(depth));
                    atomicMax(&farthest, bitcast<u32>(depth));
                }
            }
        }
    }
}

@compute @workgroup_size(WORKGROUP_SIDE, WORKGROUP_SIDE)
fn cull_lights(
    @builtin(workgroup_id) tile: vec3<u32>,
    @builtin(local_invocation_id) local: vec3<u32>,
    @builtin(local_invocation_index) invocation: u32,
) {
    let size = textureDimensions(depth_target);
    let low = tile.xy * TILE_SIZE;
    bound_depths(low, local.xy);
    workgroupBarrier();
    if invocation == 0u {
        let flipped = atomicLoad(&nearest_flipped);
        let shown = vec2<f32>(bitcast<f32>(~flipped), bitcast<f32>(atomicLoad(&farthest)));
        depth_bounds = select(vec2<f32>(FAR_DEPTH), shown, flipped != 0u);
    }
    let bounds = workgroupUniformLoad(&depth_bounds);
    let list = tile_list(low);
    var count = 0u;
    if bounds.x < FAR_DEPTH {
        let screen = vec2<f32>(size);
        let box = view_box(vec2<f32>(low) / screen, vec2<f32>(min(low + TILE_SIZE, size)) / screen, bounds);
        count = list_lights(box, list, invocation);
    }
    if invocation == 0u {
        tile_lights[list] = count;
        if count > lighting.max_lights_per_tile {
            atomicAdd(&stats.full_tiles, 1u);
        }
        atomicMax(&stats.most_lights, count);
        if bounds.x < FAR_DEPTH {
            atomicMax(&shown_depths.nearest_flipped, ~bitcast<u32>(bounds.x));
            atomicMax(&shown_depths.farthest, bitcast<u32>(bounds.y));
        }
    }
}

// Lists the lights reaching the column of the volumetric fog's cells `column`, over the depths the grid spans, into
// `tile_lights`, bound to the columns' lists: after `cull_lights`, which found the depths the frame shows. Every
// column finds the same span from them; the first writes it to `fog_span`, which no column reads.
@compute @workgroup_size(WORKGROUP_SIDE, WORKGROUP_SIDE)
fn cull_fog_columns(
    @builtin(workgroup_id) column: vec3<u32>,
    @builtin(local_invocation_index) invocation: u32,
) {
    // One invocation reads the depths the frame shows for the workgroup: each reading them would queue the GPU's
    // every invocation on the same two atomics.
    if invocation == 0u {
        column_shown_depths = ShownDepths(atomicLoad(&shown_depths.nearest_flipped), atomicLoad(&shown_depths.farthest));
    }
    let span = anchored_fog_span(workgroupUniformLoad(&column_shown_depths));
    let low = fog_screen_position(vec2<f32>(column.xy));
    let high = fog_screen_position(vec2<f32>(column.xy + 1u));
    let box = view_box(low, high, vec2<f32>(span.near, span.far));
    let list = fog_column_list(column.xy);
    let count = list_lights(box, list, invocation);
    if invocation == 0u {
        if all(column.xy == vec2<u32>(0u)) {
            fog_span = span;
        }
        tile_lights[list] = count;
        if count > lighting.max_lights_per_tile {
            atomicAdd(&stats.full_fog_columns, 1u);
        }
        atomicMax(&stats.most_fog_column_lights, count);
    }
}
