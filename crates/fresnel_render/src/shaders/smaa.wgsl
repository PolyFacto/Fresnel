// SMAA 1x (`smaa_pass.rs`; Jimenez, Echevarria, Sousa and Gutierrez, "SMAA: Enhanced Subpixel Morphological
// Antialiasing", 2012), its "high" preset, in three passes over the frame's image, sRGB-encoded
// (`anti_aliasing_pass.rs`):
//
// 1. `detect_edges`: where the luma of the image changes, between each pixel and the one at its left, and above.
// 2. `blending_weights`: the shape of the edges each pixel lies on (their length, how they end, along rows and
//    columns or diagonals), and from it, through the precomputed area texture, how much of each neighbor covers it.
// 3. `blend_neighborhood`: each pixel blended with its neighbors by those weights, with the film grain, dithered
//    into the surface.
//
// Ported from the reference implementation, `SMAA.hlsl` (https://github.com/iryoku/smaa), whose terms follow. Its
// area and search textures (`smaa/`) are the reference's own data.
//
// Copyright (C) 2013 Jorge Jimenez (jorge@iryoku.com)
// Copyright (C) 2013 Jose I. Echevarria (joseignacioechevarria@gmail.com)
// Copyright (C) 2013 Belen Masia (bmasia@unizar.es)
// Copyright (C) 2013 Fernando Navarro (fernandn@microsoft.com)
// Copyright (C) 2013 Diego Gutierrez (diegog@unizar.es)
//
// Permission is hereby granted, free of charge, to any person obtaining a copy this software and associated
// documentation files (the "Software"), to deal in the Software without restriction, including without limitation
// the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to
// permit persons to whom the Software is furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all copies or substantial portions of
// the Software. As clarification, there is no requirement that the copyright notice and permission be included in
// binary distributions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO
// THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF
// CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS
// IN THE SOFTWARE.
//
// Follows `screen_triangle.wgsl`, `filters.wgsl`, `dither.wgsl` and `film_grain.wgsl`.

// Where the last pass reads the film grain (`film_grain.wgsl`), after the image and its textures.
const FILM_GRAIN_GROUP: u32 = 1u;

// Blends the four nearest texels, stretches the edges: every pass's.
@group(0) @binding(0)
var smaa_sampler: sampler;
// The frame's image, sRGB-encoded: read by the first and the last pass.
@group(0) @binding(1)
var image: texture_2d<f32>;
// The edges the first pass finds: red where a pixel differs from the one at its left, green from the one above.
@group(0) @binding(2)
var edges_texture: texture_2d<f32>;
// The reference's precomputed areas, for each shape of edge: rows and columns on the left half, diagonals on the
// right.
@group(0) @binding(3)
var area_texture: texture_2d<f32>;
// The reference's precomputed lengths, telling how far the last step of a search went past an edge's end.
@group(0) @binding(4)
var search_texture: texture_2d<f32>;
// The weights the second pass gives each pixel: red and green for the edge above it, blue and alpha for the one
// at its left.
@group(0) @binding(5)
var weights_texture: texture_2d<f32>;

// The "high" preset: the contrast in luma that makes an edge, the steps of the searches along rows and columns
// (two pixels each) and along diagonals (one each), and how much corners are rounded (25 %).
const THRESHOLD: f32 = 0.1;
const MAX_SEARCH_STEPS: f32 = 16.0;
const MAX_SEARCH_STEPS_DIAG: f32 = 8.0;
const CORNER_ROUNDING: f32 = 0.25;
// How much more contrast a neighbor may show than an edge before it hides it.
const LOCAL_CONTRAST_ADAPTATION_FACTOR: f32 = 2.0;

// The area texture: the longest distances its rows and columns and its diagonals cover, its size in texels, and the
// share of its height each subpixel offset takes (SMAA 1x reads the first).
const AREA_MAX_DISTANCE: f32 = 16.0;
const AREA_MAX_DISTANCE_DIAG: f32 = 20.0;
const AREA_TEXEL: vec2<f32> = vec2<f32>(1.0 / 160.0, 1.0 / 560.0);
const AREA_SUBTEXTURE_HEIGHT: f32 = 1.0 / 7.0;
// The search texture's size before and after the reference cropped it.
const SEARCH_SIZE: vec2<f32> = vec2<f32>(66.0, 33.0);
const SEARCH_PACKED_SIZE: vec2<f32> = vec2<f32>(64.0, 16.0);
// A search along a row or column steps while the four edges a bilinear fetch blends are all on: above this.
const SEARCH_ALL_EDGES_ON: f32 = 0.8281;
// What turns the search texture's value into the length the last step went past the end, and the offset of the
// sampling positions the searches start from.
const SEARCH_LENGTH_SCALE: f32 = 255.0 / 127.0;
const SEARCH_LENGTH_BIAS: f32 = 3.25;
// A diagonal search goes on while both edges it reads are on: their average above this.
const DIAG_EDGES_ON: f32 = 0.9;
// What separates the two edges a bilinear fetch a quarter of a pixel off blends: 0.25 or 1 for red, 0.75 or 1 for
// green.
const DIAG_DECODE_SCALE: f32 = 5.0;
const DIAG_DECODE_GREEN: f32 = 0.75;
// The crossing edges' values the area texture is indexed by, from a bilinear fetch.
const CROSSING_EDGE_STEPS: f32 = 4.0;
// Below this total, a pixel has no weight: it shows as it is.
const MIN_WEIGHT: f32 = 1e-5;

// HLSL's rounding, which the reference's offsets assume: halves away from zero (WGSL's `round` takes them to even).
fn round_away(value: vec2<f32>) -> vec2<f32> {
    return sign(value) * floor(abs(value) + 0.5);
}

// One over the size of `texture` (the image's, as every texture of the passes), then its size, in texels: the
// reference's `SMAA_RT_METRICS`.
fn metrics(texture: texture_2d<f32>) -> vec4<f32> {
    let size = vec2<f32>(textureDimensions(texture));
    return vec4<f32>(1.0 / size, size);
}

// The edges at `uv`, `offset` pixels off, blending the four nearest.
fn edges_at(uv: vec2<f32>, offset: vec2<f32>) -> vec2<f32> {
    let texel = 1.0 / vec2<f32>(textureDimensions(edges_texture));
    return textureSampleLevel(edges_texture, smaa_sampler, uv + offset * texel, 0.0).rg;
}

// ------------------------------------------------------------------------------------------------------------------
// First pass: edges.

// The luma of the image's pixel `pixel`, clamped to the image.
fn luma_at(pixel: vec2<i32>) -> f32 {
    let last = vec2<i32>(textureDimensions(image)) - 1;
    return luminance(textureLoad(image, clamp(pixel, vec2<i32>(0), last), 0).rgb);
}

// Red where the pixel differs from the one at its left, green from the one above; nothing drawn elsewhere.
@fragment
fn detect_edges(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(position.xy);
    let center = luma_at(pixel);
    let left = luma_at(pixel + vec2<i32>(-1, 0));
    let top = luma_at(pixel + vec2<i32>(0, -1));
    let delta = abs(center - vec2<f32>(left, top));
    var edges = step(vec2<f32>(THRESHOLD), delta);
    if dot(edges, vec2<f32>(1.0)) == 0.0 {
        discard;
    }
    let right = luma_at(pixel + vec2<i32>(1, 0));
    let bottom = luma_at(pixel + vec2<i32>(0, 1));
    let left_left = luma_at(pixel + vec2<i32>(-2, 0));
    let top_top = luma_at(pixel + vec2<i32>(0, -2));
    let near = max(delta, abs(center - vec2<f32>(right, bottom)));
    let far = max(near, abs(vec2<f32>(left, top) - vec2<f32>(left_left, top_top)));
    // An edge much weaker than the strongest around it is not one the eye follows.
    edges *= step(vec2<f32>(max(far.x, far.y)), LOCAL_CONTRAST_ADAPTATION_FACTOR * delta);
    return vec4<f32>(edges, 0.0, 0.0);
}

// ------------------------------------------------------------------------------------------------------------------
// Second pass: blending weights. Diagonals first.

// The two edges a bilinear fetch a quarter of a pixel off blends, red and green, back to 0 or 1.
fn decode_diag_pair(blended: vec2<f32>) -> vec2<f32> {
    let red = blended.x * abs(DIAG_DECODE_SCALE * blended.x - DIAG_DECODE_SCALE * DIAG_DECODE_GREEN);
    return round_away(vec2<f32>(red, blended.y));
}

// How far a diagonal search went (`distance`: steps, then whether the last edges were both on) and the edges it
// ended on.
struct DiagSearch {
    distance: vec2<f32>,
    end: vec2<f32>,
}

// Searches from `uv` along the diagonal `direction` (an edge at the left and above, alternating); with
// `is_crossing`, the diagonal of edges at the right and above, read in one fetch.
fn search_diag(uv: vec2<f32>, direction: vec2<f32>, is_crossing: bool, m: vec4<f32>) -> DiagSearch {
    var coord = vec4<f32>(uv, -1.0, 1.0);
    if is_crossing {
        coord.x += 0.25 * m.x;
    }
    var end = vec2<f32>(0.0);
    loop {
        if !(coord.z < MAX_SEARCH_STEPS_DIAG - 1.0 && coord.w > DIAG_EDGES_ON) {
            break;
        }
        coord = vec4<f32>(coord.xy + m.xy * direction, coord.z + 1.0, coord.w);
        end = textureSampleLevel(edges_texture, smaa_sampler, coord.xy, 0.0).rg;
        if is_crossing {
            end = decode_diag_pair(end);
        }
        coord.w = dot(end, vec2<f32>(0.5));
    }
    return DiagSearch(coord.zw, end);
}

// The weights of a diagonal `distance` long (to each end, in steps), ending in the crossing edges `crossing`.
fn area_diag(distance: vec2<f32>, crossing: vec2<f32>) -> vec2<f32> {
    var uv = AREA_MAX_DISTANCE_DIAG * crossing + distance;
    uv = AREA_TEXEL * uv + 0.5 * AREA_TEXEL;
    // Diagonals take the right half of the texture.
    uv.x += 0.5;
    return textureSampleLevel(area_texture, smaa_sampler, uv, 0.0).rg;
}

// Removes the crossing edges where the search did not find the line's end.
fn ended_crossing(crossing: vec2<f32>, found: vec2<f32>) -> vec2<f32> {
    return select(crossing, vec2<f32>(0.0), found >= vec2<f32>(DIAG_EDGES_ON));
}

// The weights of the diagonal lines through the pixel at `uv`, whose edges are `edges`: zero if it lies on none.
fn diag_weights(uv: vec2<f32>, edges: vec2<f32>, m: vec4<f32>) -> vec2<f32> {
    var weights = vec2<f32>(0.0);
    // The line of edges at the left and above, down to the left then up to the right.
    var d = vec4<f32>(0.0);
    if edges.r > 0.0 {
        let search = search_diag(uv, vec2<f32>(-1.0, 1.0), false, m);
        d.x = search.distance.x + f32(search.end.y > DIAG_EDGES_ON);
        d.z = search.distance.y;
    }
    let up = search_diag(uv, vec2<f32>(1.0, -1.0), false, m);
    d.y = up.distance.x;
    d.w = up.distance.y;
    if d.x + d.y > 2.0 {
        let coords = vec4<f32>(-d.x + 0.25, d.x, d.y, -d.y - 0.25) * m.xyxy + uv.xyxy;
        let fetched = vec4<f32>(edges_at(coords.xy, vec2<f32>(-1.0, 0.0)), edges_at(coords.zw, vec2<f32>(1.0, 0.0)));
        let decoded = vec4<f32>(decode_diag_pair(fetched.xy), decode_diag_pair(fetched.zw));
        let c = decoded.yxwz;
        let crossing = ended_crossing(2.0 * c.xz + c.yw, d.zw);
        weights += area_diag(d.xy, crossing);
    }
    // The line of edges at the right and above, up to the left then down to the right.
    let back = search_diag(uv, vec2<f32>(-1.0, -1.0), true, m);
    d.x = back.distance.x;
    d.z = back.distance.y;
    if edges_at(uv, vec2<f32>(1.0, 0.0)).r > 0.0 {
        let forth = search_diag(uv, vec2<f32>(1.0, 1.0), true, m);
        d.y = forth.distance.x + f32(forth.end.y > DIAG_EDGES_ON);
        d.w = forth.distance.y;
    } else {
        d.y = 0.0;
        d.w = 0.0;
    }
    if d.x + d.y > 2.0 {
        let coords = vec4<f32>(-d.x, -d.x, d.y, d.y) * m.xyxy + uv.xyxy;
        let c = vec4<f32>(
            edges_at(coords.xy, vec2<f32>(-1.0, 0.0)).g,
            edges_at(coords.xy, vec2<f32>(0.0, -1.0)).r,
            edges_at(coords.zw, vec2<f32>(1.0, 0.0)).gr,
        );
        let crossing = ended_crossing(2.0 * c.xz + c.yw, d.zw);
        weights += area_diag(d.xy, crossing).gr;
    }
    return weights;
}

// Then rows and columns.

// How far the last step of a search went past the line's end, from the edges `edges` it fetched; `side` 0 for a
// search to the left or up, a half to the right or down.
fn search_length(edges: vec2<f32>, side: f32) -> f32 {
    // The texture is flipped vertically, the two sides each taking half its width.
    let scale = (SEARCH_SIZE * vec2<f32>(0.5, -1.0) + vec2<f32>(-1.0, 1.0)) / SEARCH_PACKED_SIZE;
    let bias = (SEARCH_SIZE * vec2<f32>(side, 1.0) + vec2<f32>(0.5, -0.5)) / SEARCH_PACKED_SIZE;
    return textureSampleLevel(search_texture, smaa_sampler, scale * edges + bias, 0.0).r;
}

// Searches from `start` along the row, by `stride` (two pixels, left or right), until `end` or the line's end;
// returns where the line ends, in texture coordinates.
fn search_row(start: vec2<f32>, stride: f32, end: f32, side: f32, m: vec4<f32>) -> f32 {
    var uv = start;
    var edges = vec2<f32>(0.0, 1.0);
    loop {
        let is_before_end = select((uv.x < end), (uv.x > end), stride < 0.0);
        if !(is_before_end && edges.g > SEARCH_ALL_EDGES_ON && edges.r == 0.0) {
            break;
        }
        edges = textureSampleLevel(edges_texture, smaa_sampler, uv, 0.0).rg;
        uv.x += stride * m.x;
    }
    let offset = -SEARCH_LENGTH_SCALE * search_length(edges, side) + SEARCH_LENGTH_BIAS;
    return uv.x - sign(stride) * m.x * offset;
}

// What `search_row` does along the column, by `stride` (two pixels, up or down).
fn search_column(start: vec2<f32>, stride: f32, end: f32, side: f32, m: vec4<f32>) -> f32 {
    var uv = start;
    var edges = vec2<f32>(1.0, 0.0);
    loop {
        let is_before_end = select((uv.y < end), (uv.y > end), stride < 0.0);
        if !(is_before_end && edges.r > SEARCH_ALL_EDGES_ON && edges.g == 0.0) {
            break;
        }
        edges = textureSampleLevel(edges_texture, smaa_sampler, uv, 0.0).rg;
        uv.y += stride * m.y;
    }
    let offset = -SEARCH_LENGTH_SCALE * search_length(edges.gr, side) + SEARCH_LENGTH_BIAS;
    return uv.y - sign(stride) * m.y * offset;
}

// The weights of a line `distance` pixels long to each end (square-rooted: the texture is compressed
// quadratically), ending in the crossing edges `crossing`.
fn area(distance: vec2<f32>, crossing: vec2<f32>) -> vec2<f32> {
    // Rounding keeps bilinear filtering's imprecision out of the index.
    var uv = AREA_MAX_DISTANCE * round_away(CROSSING_EDGE_STEPS * crossing) + distance;
    uv = AREA_TEXEL * uv + 0.5 * AREA_TEXEL;
    return textureSampleLevel(area_texture, smaa_sampler, uv, 0.0).rg;
}

// How much of `weights` a corner keeps, from the crossing edges `crossing` (the line's two ends, a pixel before and
// two after it) and the line's `distance` to each end: sharp corners are rounded by `CORNER_ROUNDING` only.
fn corner_factor(crossing: vec4<f32>, distance: vec2<f32>) -> vec2<f32> {
    let nearer = step(distance.xy, distance.yx);
    // A pixel at the middle of a line is blended less.
    let rounding = (1.0 - CORNER_ROUNDING) * nearer / (nearer.x + nearer.y);
    return saturate(vec2<f32>(
        1.0 - rounding.x * crossing.x - rounding.y * crossing.y,
        1.0 - rounding.x * crossing.z - rounding.y * crossing.w,
    ));
}

// The weights of the row through the pixel at `uv`, at `position`, whose edge is above it.
fn row_weights(uv: vec2<f32>, position: vec2<f32>, m: vec4<f32>) -> vec2<f32> {
    // Searches start a quarter of a pixel left (or right) and an eighth above, to fetch four edges at once.
    let left_start = m.xy * vec2<f32>(-0.25, -0.125) + uv;
    let right_start = m.xy * vec2<f32>(1.25, -0.125) + uv;
    let left_end = left_start.x - 2.0 * MAX_SEARCH_STEPS * m.x;
    let right_end = right_start.x + 2.0 * MAX_SEARCH_STEPS * m.x;
    let left = search_row(left_start, -2.0, left_end, 0.0, m);
    let right = search_row(right_start, 2.0, right_end, 0.5, m);
    // The crossing edges, a quarter of a pixel above, two at a time.
    let crossing_y = uv.y - 0.25 * m.y;
    let crossing_left = textureSampleLevel(edges_texture, smaa_sampler, vec2<f32>(left, crossing_y), 0.0).r;
    let crossing_right = edges_at(vec2<f32>(right, crossing_y), vec2<f32>(1.0, 0.0)).r;
    let distance = abs(round_away(m.zz * vec2<f32>(left, right) - position.xx));
    let weights = area(sqrt(distance), vec2<f32>(crossing_left, crossing_right));
    let corners = vec4<f32>(
        edges_at(vec2<f32>(left, uv.y), vec2<f32>(0.0, 1.0)).r,
        edges_at(vec2<f32>(right, uv.y), vec2<f32>(1.0, 1.0)).r,
        edges_at(vec2<f32>(left, uv.y), vec2<f32>(0.0, -2.0)).r,
        edges_at(vec2<f32>(right, uv.y), vec2<f32>(1.0, -2.0)).r,
    );
    return weights * corner_factor(corners, distance);
}

// The weights of the column through the pixel at `uv`, at `position`, whose edge is at its left.
fn column_weights(uv: vec2<f32>, position: vec2<f32>, m: vec4<f32>) -> vec2<f32> {
    let up_start = m.xy * vec2<f32>(-0.125, -0.25) + uv;
    let down_start = m.xy * vec2<f32>(-0.125, 1.25) + uv;
    let up_end = up_start.y - 2.0 * MAX_SEARCH_STEPS * m.y;
    let down_end = down_start.y + 2.0 * MAX_SEARCH_STEPS * m.y;
    let up = search_column(up_start, -2.0, up_end, 0.0, m);
    let down = search_column(down_start, 2.0, down_end, 0.5, m);
    let crossing_x = uv.x - 0.25 * m.x;
    let crossing_up = textureSampleLevel(edges_texture, smaa_sampler, vec2<f32>(crossing_x, up), 0.0).g;
    let crossing_down = edges_at(vec2<f32>(crossing_x, down), vec2<f32>(0.0, 1.0)).g;
    let distance = abs(round_away(m.ww * vec2<f32>(up, down) - position.yy));
    let weights = area(sqrt(distance), vec2<f32>(crossing_up, crossing_down));
    let corners = vec4<f32>(
        edges_at(vec2<f32>(uv.x, up), vec2<f32>(1.0, 0.0)).g,
        edges_at(vec2<f32>(uv.x, down), vec2<f32>(1.0, 1.0)).g,
        edges_at(vec2<f32>(uv.x, up), vec2<f32>(-2.0, 0.0)).g,
        edges_at(vec2<f32>(uv.x, down), vec2<f32>(-2.0, 1.0)).g,
    );
    return weights * corner_factor(corners, distance);
}

// How much each neighbor covers the pixel: red and green for the edge above it (from the left, then the right),
// blue and alpha for the one at its left. Diagonals take precedence over rows.
@fragment
fn blending_weights(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let m = metrics(edges_texture);
    let uv = position.xy * m.xy;
    var edges = textureSampleLevel(edges_texture, smaa_sampler, uv, 0.0).rg;
    var above = vec2<f32>(0.0);
    var left = vec2<f32>(0.0);
    if edges.g > 0.0 {
        above = diag_weights(uv, edges, m);
        if above.x == -above.y {
            above = row_weights(uv, position.xy, m);
        } else {
            // A diagonal: its weights cover the edge at the left too.
            edges.r = 0.0;
        }
    }
    if edges.r > 0.0 {
        left = column_weights(uv, position.xy, m);
    }
    return vec4<f32>(above, left);
}

// ------------------------------------------------------------------------------------------------------------------
// Third pass: blending.

// The image's encoded color at `uv`, blending the four nearest texels.
fn color_at(uv: vec2<f32>) -> vec3<f32> {
    return textureSampleLevel(image, smaa_sampler, uv, 0.0).rgb;
}

// The pixel blended with its neighbors by the weights of the edges around it, with the film grain, dithered into
// the surface.
@fragment
fn blend_neighborhood(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let m = metrics(image);
    let uv = position.xy * m.xy;
    let weights = textureSampleLevel(weights_texture, smaa_sampler, uv, 0.0);
    // Right, below, left, above: the weights the pixel's own edges and its right and lower neighbors' give it.
    let a = vec4<f32>(
        textureSampleLevel(weights_texture, smaa_sampler, uv + vec2<f32>(m.x, 0.0), 0.0).a,
        textureSampleLevel(weights_texture, smaa_sampler, uv + vec2<f32>(0.0, m.y), 0.0).g,
        weights.z,
        weights.x,
    );
    var color: vec3<f32>;
    if dot(a, vec4<f32>(1.0)) < MIN_WEIGHT {
        color = color_at(uv);
    } else {
        // Blends along the direction of the strongest weight only, toward both sides, through the sampler.
        let is_horizontal = max(a.x, a.z) > max(a.y, a.w);
        let offsets = select(vec4<f32>(0.0, a.y, 0.0, a.w), vec4<f32>(a.x, 0.0, a.z, 0.0), is_horizontal);
        var shares = select(a.yw, a.xz, is_horizontal);
        shares /= shares.x + shares.y;
        let coords = offsets * vec4<f32>(m.xy, -m.xy) + uv.xyxy;
        color = shares.x * color_at(coords.xy) + shares.y * color_at(coords.zw);
    }
    let pixel = vec2<i32>(position.xy);
    return vec4<f32>(dither_encoded(grained(color, pixel), pixel), 1.0);
}
