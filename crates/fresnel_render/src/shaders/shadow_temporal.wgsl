// The shadows smoothed in time (`shadow_pass.rs`, ADR 0053): each pixel of the shadows blends the visibility found
// this frame with what it held before, found where it stood through the motion the G-buffer holds; the noise
// moving the steps each frame averages out over the frames, thin casters a frame misses included. Where what the
// pixel shows was hidden before (its depth there disagrees), and in the channels whose light just took them, the
// frame's alone. The history is kept within the least and the most visibility around the pixel this frame: where
// a shadow just left (a walking character's), the history is lit again at once instead of trailing; at a
// shadow's edge, where the frame's noise spans both, it stays whole. Into the history the next frame reads.
// Follows `view.wgsl`, `octahedral.wgsl`, `screen_triangle.wgsl`, `gbuffer.wgsl`, `shadow_settings.wgsl` and
// `shadow_group.wgsl`.

// The visibility found this frame (`shadow_march.wgsl`).
@group(2) @binding(1)
var found: texture_2d<f32>;
// What each pixel of the shadows held at the previous frame.
@group(2) @binding(2)
var history: texture_2d<f32>;
// The front and the back of what the screen shows, this frame and the previous one (`shadow_depth.wgsl`).
@group(2) @binding(3)
var depths: texture_2d<f32>;
@group(2) @binding(4)
var previous_depths: texture_2d<f32>;
// The normal and the motion of each pixel of the shadows (`shadow_depth.wgsl`).
@group(2) @binding(5)
var guide: texture_2d<f32>;

// The share of the frame's visibility in what a pixel holds: the history keeps the rest, about the last twenty
// frames. A tenth, half as many frames, left the soft edges of the Low preset's shadows (8 steps) flickering
// twice as much without the temporal anti-aliasing; a moving shadow does not trail, the neighborhood's range
// bounds its history.
const CURRENT_SHARE: f32 = 0.05;
// Meters by which what a pixel showed before may stand off where it stands now and still be the same thing:
// more than a walking character moves between two frames, less than what stands apart in depth (a pillar and the
// floor behind it).
const SAME_SURFACE_M: f32 = 0.15;
// The least weight of the history's texels still holding what the pixel shows: below, the history is lost.
const MIN_HISTORY_WEIGHT: f32 = 1e-3;
// The neighborhood whose least and most visibility the history is kept within: from -2 to 2 pixels each way.
// Where few of the frame's steps find a caster (a shadow's soft edge), 3 × 3 pixels often all miss it, and the
// history, kept within them, followed the noise: a mottled shadow.
const NEIGHBORHOOD_REACH: i32 = 2;

// What the history holds of a pixel.
struct Reprojected {
    visibility: vec4<f32>,
    // False where every texel near showed something else, or lay off the screen.
    is_found: bool,
}

// The history at `previous` (a position in the shadows' pixels, at the previous frame) for a pixel at `expected`
// depth then: its four nearest texels blended, those showing something else left out.
fn reprojected(previous: vec2<f32>, expected: f32) -> Reprojected {
    let texel = previous - 0.5;
    let base = vec2<i32>(floor(texel));
    let fraction = texel - floor(texel);
    let last = vec2<i32>(textureDimensions(history)) - 1;
    let tolerance = SAME_SURFACE_M * shadow.depth_per_meter;
    var sum = vec4<f32>(0.0);
    var weight = 0.0;
    for (var y = 0; y <= 1; y++) {
        for (var x = 0; x <= 1; x++) {
            let corner = vec2<i32>(x, y);
            let at = base + corner;
            if any(at < vec2<i32>(0)) || any(at > last) {
                continue;
            }
            let bilinear = bilinear_weight(corner, fraction);
            let was = textureLoad(previous_depths, at, 0).r;
            if abs(was - expected) <= tolerance {
                sum += textureLoad(history, at, 0) * bilinear;
                weight += bilinear;
            }
        }
    }
    if weight < MIN_HISTORY_WEIGHT {
        return Reprojected(vec4<f32>(0.0), false);
    }
    return Reprojected(sum / weight, true);
}

@fragment
fn fragment_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let cell = vec2<i32>(position.xy);
    let current = textureLoad(found, cell, 0);
    let front = textureLoad(depths, cell, 0).r;
    if shadow.has_history == 0u || front >= FAR_DEPTH {
        return current;
    }
    // The least and the most visibility around the pixel this frame.
    let last = vec2<i32>(textureDimensions(found)) - 1;
    var least = current;
    var most = current;
    for (var y = -NEIGHBORHOOD_REACH; y <= NEIGHBORHOOD_REACH; y++) {
        for (var x = -NEIGHBORHOOD_REACH; x <= NEIGHBORHOOD_REACH; x++) {
            let neighbor = textureLoad(found, clamp(cell + vec2<i32>(x, y), vec2<i32>(0), last), 0);
            least = min(least, neighbor);
            most = max(most, neighbor);
        }
    }
    // Where the pixel stood at the previous frame, and the depth it had there if it did not move.
    let size = vec2<f32>(textureDimensions(found));
    let screen = vec2<f32>(textureDimensions(depth_target));
    let world = world_position(screen_position(position.xy), screen, front);
    let previous_clip = view.previous_view_projection * vec4<f32>(world, 1.0);
    let expected = previous_clip.z / previous_clip.w;
    let previous_uv = position.xy / size - textureLoad(guide, cell, 0).ba;
    let was = reprojected(previous_uv * size, expected);
    var blended = current;
    if was.is_found {
        blended = mix(clamp(was.visibility, least, most), current, CURRENT_SHARE);
    }
    // The channels whose light just took them start again from the frame's visibility.
    for (var channel = 0u; channel < SHADOW_CHANNELS; channel += 1u) {
        if (shadow.new_channels & (1u << channel)) != 0u {
            blended[channel] = current[channel];
        }
    }
    return blended;
}
