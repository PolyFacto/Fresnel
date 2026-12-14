// The shadows smoothed in time (`shadow_pass.rs`, ADR 0053, ADR 0083): each pixel of the shadows blends the
// visibility found this frame with what it held before, found where it stood through the motion the G-buffer holds;
// the noise moving the steps each frame averages out over the frames, thin casters a frame misses included. Each
// light's history is read in the channel it held there, wherever that was (`matched`): where a light was not cast
// there before (what the pixel shows was hidden, its depth there disagrees, or the place chose other lights), and in
// the slots whose light just took them, the frame's alone. The history is kept within the least and the most
// visibility of the same light around the pixel this frame: where a shadow just left (a walking character's), the
// history is lit again at once instead of trailing; at a shadow's edge, where the frame's noise spans both, it stays
// whole. Into the history the next frame reads. Follows `view.wgsl`, `octahedral.wgsl`, `screen_triangle.wgsl`,
// `gbuffer.wgsl`, `light_records.wgsl`, `shadow_settings.wgsl`, `shadow_group.wgsl` and `shadow_history.wgsl`.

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
// The slots of each pixel, this frame and the previous one (`shadow_march.wgsl`).
@group(2) @binding(6)
var slots: texture_2d<u32>;
@group(2) @binding(7)
var previous_slots: texture_2d<u32>;

// The share of the frame's visibility in what a pixel holds: the history keeps the rest, about the last twenty
// frames. A tenth, half as many frames, left the soft edges of the Low preset's shadows (8 steps) flickering
// twice as much without the temporal anti-aliasing; a moving shadow does not trail, the neighborhood's range
// bounds its history.
const CURRENT_SHARE: f32 = 0.05;
// The least weight of the history's texels still holding what the pixel shows: below, the history is lost.
const MIN_HISTORY_WEIGHT: f32 = 1e-3;
// The neighborhood whose least and most visibility the history is kept within: from -2 to 2 pixels each way.
// Where few of the frame's steps find a caster (a shadow's soft edge), 3 × 3 pixels often all miss it, and the
// history, kept within them, followed the noise: a mottled shadow.
const NEIGHBORHOOD_REACH: i32 = 2;

// What the history holds of a pixel, by channel: its visibility, and whether it was found.
struct Reprojected {
    visibility: vec4<f32>,
    // 1 in the channels whose light some texel near held, on the same surface; 0 in the others.
    is_found: vec4<f32>,
}

// The history at `previous` (a position in the shadows' pixels, at the previous frame) of a pixel of slots `wanted`,
// at `expected` depth then: its four nearest texels blended, each light from the channel it held there, those
// showing something else left out.
fn reprojected(previous: vec2<f32>, expected: f32, wanted: u32) -> Reprojected {
    let texel = previous - 0.5;
    let base = vec2<i32>(floor(texel));
    let fraction = texel - floor(texel);
    let last = vec2<i32>(textureDimensions(history)) - 1;
    var sum = vec4<f32>(0.0);
    var weight = vec4<f32>(0.0);
    for (var y = 0; y <= 1; y++) {
        for (var x = 0; x <= 1; x++) {
            let corner = vec2<i32>(x, y);
            let at = base + corner;
            if any(at < vec2<i32>(0)) || any(at > last) {
                continue;
            }
            if is_same_surface(textureLoad(previous_depths, at, 0).r, expected) {
                let held = matched(textureLoad(history, at, 0), textureLoad(previous_slots, at, 0).r, wanted);
                let tap = held.found * bilinear_weight(corner, fraction);
                sum += held.values * tap;
                weight += tap;
            }
        }
    }
    let is_found = step(vec4<f32>(MIN_HISTORY_WEIGHT), weight);
    return Reprojected(sum / max(weight, vec4<f32>(MIN_HISTORY_WEIGHT)), is_found);
}

@fragment
fn fragment_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let cell = vec2<i32>(position.xy);
    let current = textureLoad(found, cell, 0);
    let front = textureLoad(depths, cell, 0).r;
    if shadow.has_history == 0u || front >= FAR_DEPTH {
        return current;
    }
    let wanted = textureLoad(slots, cell, 0).r;
    // The least and the most visibility of each channel's light around the pixel this frame.
    let last = vec2<i32>(textureDimensions(found)) - 1;
    var least = current;
    var most = current;
    for (var y = -NEIGHBORHOOD_REACH; y <= NEIGHBORHOOD_REACH; y++) {
        for (var x = -NEIGHBORHOOD_REACH; x <= NEIGHBORHOOD_REACH; x++) {
            let at = clamp(cell + vec2<i32>(x, y), vec2<i32>(0), last);
            let neighbor = matched(textureLoad(found, at, 0), textureLoad(slots, at, 0).r, wanted);
            let is_found = neighbor.found > vec4<f32>(0.0);
            least = select(least, min(least, neighbor.values), is_found);
            most = select(most, max(most, neighbor.values), is_found);
        }
    }
    let size = vec2<f32>(textureDimensions(found));
    let previous = previous_of(position.xy, size, front, textureLoad(guide, cell, 0).ba);
    let was = reprojected(previous.position, previous.depth, wanted);
    let held = mix(clamp(was.visibility, least, most), current, CURRENT_SHARE);
    var blended = mix(current, held, was.is_found);
    // The slots whose light just took them start again from the frame's visibility.
    for (var channel = 0u; channel < SHADOW_CHANNELS; channel += 1u) {
        let slot = slot_of(wanted, channel);
        if slot != NO_SLOT && (shadow.new_slots & (1u << slot)) != 0u {
            blended[channel] = current[channel];
        }
    }
    return blended;
}
