// The shadows found (`shadow_pass.rs`, ADR 0052, ADR 0053, ADR 0061, ADR 0083): each pixel of the shadows first
// chooses the lights it casts the shadows of, among every slot's: the few lighting its surface most, unshadowed, a
// light kept from the previous frame giving its place only to one lighting it `TAKEOVER_RATIO` times more. Then, for
// each, the shadow map its light's meshes were drawn into (`shadow_meshes.wgsl`); where they leave it lit, a way
// towards the light, drawn across the screen, reading at steps along it the front and the back of what the screen
// shows there (`shadow_depth.wgsl`), and of the nearest surface it hides (`shadow_hidden.wgsl`); the pixel is in
// shadow when a step lies inside either: behind its front, before its back. What a mesh casts has no thickness on
// the screen: each surface casts its shadow one way only. Steps crowd near the pixel, where contact shadows need
// them, and spread towards the light; a noise of the pixel and the frame moves them along the way, which the history
// then averages. Into the raw visibility of each channel, 0 in shadow, 1 lit, and the pixel's slots, saying whose
// (`shadow_settings.wgsl`). Follows `view.wgsl`, `octahedral.wgsl`, `screen_triangle.wgsl`, `gbuffer.wgsl`,
// `light_records.wgsl`, `light_reach.wgsl`, `shadow_settings.wgsl`, `shadow_group.wgsl`, `shadow_history.wgsl` and
// `shadow_meshes.wgsl`.

// The front and the back of what the screen shows, at the shadows' resolution (`shadow_depth.wgsl`).
@group(2) @binding(1)
var depths: texture_2d<f32>;
// The normal and the motion of each pixel of the shadows (`shadow_depth.wgsl`).
@group(2) @binding(2)
var guide: texture_2d<f32>;
// The front and the back of the nearest surface behind what the screen shows (`shadow_hidden.wgsl`).
@group(2) @binding(3)
var hidden: texture_2d<f32>;
// The front and the back of what the screen showed, and the slots of each pixel, at the previous frame.
@group(2) @binding(4)
var previous_depths: texture_2d<f32>;
@group(2) @binding(5)
var previous_slots: texture_2d<u32>;
// How many sampled places were crowded (`CROWDED`): read back to warn the level's designer.
@group(2) @binding(6)
var<storage, read_write> crowded_places: atomic<u32>;

// Meters before a point light the way stops: what glows around the light (a brazier's flames) does not hide it.
const SHADOW_LIGHT_CLEARANCE_M: f32 = 0.3;
// How the steps spread along a way towards the directional light: the `n`-th of `N` at
// `(n / N)^STEP_SPACING_POWER` of it, crowded near the pixel, where contact shadows need them.
const STEP_SPACING_POWER: f32 = 2.0;

// Interleaved gradient noise (Jimenez, "Next Generation Post Processing in Call of Duty: Advanced Warfare", 2014):
// neighboring pixels take values far apart, in a pattern whose small blurs average out; moved each frame by a
// step that walks it over every value before repeating.
const NOISE_PIXEL_WEIGHTS: vec2<f32> = vec2<f32>(0.06711056, 0.00583715);
const NOISE_SCALE: f32 = 52.9829189;
const NOISE_FRAME_STEP: f32 = 5.588238;
// Frames before the noise's pattern repeats.
const NOISE_PERIOD: u32 = 64u;
// How many times more a light must light a place than the weakest of the lights the place kept from the previous
// frame to take its place there: flickering fires, or two lights of about the same weight, do not swap their shadows
// back and forth.
const TAKEOVER_RATIO: f32 = 2.0;
// The share of the light reaching a place, from the lights casting shadows, from which a light left without its
// shadows there (more than `SHADOW_CHANNELS` lighting it) marks the place crowded: a fainter one is not missed.
const CROWDED_SHARE: f32 = 0.1;
// Pixels of the shadows along each side of the square of them one of which is counted among the crowded places: the
// count tells how much of the screen is crowded without every pixel adding to one counter.
const CROWDED_SAMPLE_SPACING: u32 = 8u;

// The noise of the pixel of the shadows at `position` this frame, from 0 to 1.
fn shadow_noise(position: vec2<f32>) -> f32 {
    let moved = position + NOISE_FRAME_STEP * f32(shadow.frame % NOISE_PERIOD);
    return fract(NOISE_SCALE * fract(dot(moved, NOISE_PIXEL_WEIGHTS)));
}

// Where `world` shows on a screen of `size` pixels: pixels from its top-left corner in `xy`, the depth buffer's
// value in `z`. The inverse of `world_position`.
fn screen_point(world: vec3<f32>, size: vec2<f32>) -> vec3<f32> {
    let clip = view.view_projection * vec4<f32>(world, 1.0);
    let device = clip.xyz / clip.w;
    return vec3<f32>((device.x * 0.5 + 0.5) * size.x, (0.5 - device.y * 0.5) * size.y, device.z);
}

// Whether `depth`, a depth buffer value, lies inside a surface of `front_back`: behind its front by more than
// `bias`, before its back.
fn is_inside(depth: f32, front_back: vec2<f32>, bias: f32) -> bool {
    return depth > front_back.x + bias && depth < front_back.y;
}

// Where the step at `share` of the steps (from 0 to 1) stands along the way, as a share of it. Towards the
// directional light, crowded near the pixel. Towards a point light, crowded at both ends: what holds a light (a
// brazier's bowl, a lantern's frame) stands near it and shadows a wide cone, which steps spread evenly there would
// miss in turns, frame after frame, leaving a mottled shadow.
fn step_place(share: f32, ends_at_light: bool) -> f32 {
    if ends_at_light {
        return smoothstep(0.0, 1.0, share);
    }
    return pow(share, STEP_SPACING_POWER);
}

// How much of a light from `to_light`, a unit direction, reaches the surface at `at`, of `normal`, on a screen of
// `size` pixels: 0 in shadow, 1 lit. The way looks `reach_m` meters towards the light, and `ends_at_light` when
// that is a point light's position.
fn light_visibility(
    at: vec3<f32>,
    normal: vec3<f32>,
    to_light: vec3<f32>,
    reach_m: f32,
    ends_at_light: bool,
    size: vec2<f32>,
    noise: f32,
) -> f32 {
    if dot(normal, to_light) <= 0.0 {
        // The surface faces away from the light: in its own shadow. The lighting lights none of it anyway, but the
        // floor next to it reads it where a pixel of the shadows covers both (`shadow_mask.wgsl`): lit, it would
        // show a lit rim around the foot of a prop standing in shadow.
        return 0.0;
    }
    if reach_m <= 0.0 {
        return 1.0;
    }
    let start = at + normal * SHADOW_NORMAL_OFFSET_M;
    let near = screen_point(start, size);
    let far = screen_point(start + to_light * reach_m, size);
    let bias = SHADOW_DEPTH_BIAS_M * shadow.depth_per_meter;
    let scale = f32(shadow.scale);
    let steps = f32(shadow.steps);
    for (var step = 0u; step < shadow.steps; step += 1u) {
        let along = mix(near, far, step_place((f32(step) + noise) / steps, ends_at_light));
        if any(along.xy < vec2<f32>(0.0)) || any(along.xy >= size) {
            // Out of the screen: nothing more the camera sees can hide the light.
            break;
        }
        let cell = vec2<i32>(along.xy / scale);
        let front_back = textureLoad(depths, cell, 0).rg;
        if is_inside(along.z, front_back, bias) {
            return 0.0;
        }
        // Behind what the screen shows: inside what it hides there, if anything. Most steps stand in front of it,
        // and do not read the hidden layer.
        if along.z >= front_back.y && is_inside(along.z, textureLoad(hidden, cell, 0).rg, bias) {
            return 0.0;
        }
    }
    return 1.0;
}

// How much of the light of `slot` reaches the surface at `at`, of `normal`. The meshes' shadow first: a single
// read, which spares the march where it is dark.
fn slot_visibility(slot: u32, at: vec3<f32>, normal: vec3<f32>, size: vec2<f32>, noise: f32) -> f32 {
    let caster = shadow.slots[slot].caster;
    let reach_m = shadow.slots[slot].reach.x;
    switch u32(caster.w) {
        case SUN: {
            let by_mesh = mesh_visibility(slot, at, normal, caster.xyz);
            if by_mesh <= 0.0 {
                return 0.0;
            }
            return min(by_mesh, light_visibility(at, normal, caster.xyz, reach_m, false, size, noise));
        }
        case POINT: {
            let to_light = caster.xyz - at;
            let distance = length(to_light);
            if distance >= reach_m {
                // Beyond the light's range: it lights nothing here.
                return 1.0;
            }
            let direction = to_light / max(distance, SHADOW_LIGHT_CLEARANCE_M);
            let by_mesh = mesh_visibility(slot, at, normal, direction);
            if by_mesh <= 0.0 {
                return 0.0;
            }
            let reach_to_light = distance - SHADOW_LIGHT_CLEARANCE_M;
            return min(by_mesh, light_visibility(at, normal, direction, reach_to_light, true, size, noise));
        }
        default: {
            return 1.0;
        }
    }
}

// How much the light of `slot` brings the place at `at`, as a place weighs the lights it casts the shadows of: the
// luminance of the illuminance of a surface facing it there, unshadowed, or 0 where it lights nothing (beyond its
// range, out of its cone, behind its side). Whichever way the surface there faces: the floor and the foot of the wall
// standing on it are one place and cast the shadows of the same lights, or the floor, blended at the screen's
// resolution with the wall's pixels, would lose its shadows along the wall's foot (`shadow_mask.wgsl`).
fn slot_weight(slot: u32, at: vec3<f32>) -> f32 {
    let held = shadow.slots[slot];
    switch u32(held.caster.w) {
        case SUN: {
            return held.reach.y;
        }
        case POINT: {
            let light = held.light;
            let kind = light_kind(light);
            let to_light = light.position - at;
            let distance_squared = dot(to_light, to_light);
            // An area light's range is measured from its rectangle, a point or spot light's from it.
            var reach_squared = distance_squared;
            if kind == LIGHT_AREA {
                reach_squared = area_light_distance_squared(at, light, held.shape);
            }
            let range_squared = light.range_m * light.range_m;
            if reach_squared < 0.0 || reach_squared >= range_squared {
                return 0.0;
            }
            let near_squared = max(distance_squared, SHADOW_LIGHT_CLEARANCE_M * SHADOW_LIGHT_CLEARANCE_M);
            let direction = to_light * inverseSqrt(near_squared);
            var share = 1.0;
            if kind == LIGHT_SPOT {
                share = spot_cone(held.shape, direction);
            } else if kind == LIGHT_AREA {
                let facing = normalize(cross(held.shape.first.xyz, held.shape.second.xyz));
                share = max(dot(facing, -direction), 0.0);
            }
            return held.reach.y * share * range_fade(reach_squared, range_squared) / near_squared;
        }
        default: {
            return 0.0;
        }
    }
}

// The slots of the lights the place at `at` casts the shadows of, as a pixel's slots: at most
// `max_lights`, those lighting it most, the lights `kept` (the pixel's slots at the previous frame) weighing
// `TAKEOVER_RATIO` times their light; in the order of their slots, so that neighbors choosing the same lights hold
// them in the same channels. `CROWDED` where a light left out brings `CROWDED_SHARE` of their light or more.
fn chosen_slots(at: vec3<f32>, kept: u32) -> u32 {
    let kept_slots = slots_of(kept);
    // The `SHADOW_CHANNELS` ranking first, the most first, by their weight (`kept` ones' raised), and their light;
    // an empty channel ranks 0, below any light.
    var slots = vec4<u32>(NO_SLOT);
    var ranks = vec4<f32>(0.0);
    var lights = vec4<f32>(0.0);
    var total = 0.0;
    var left_out = 0.0;
    for (var slot = 0u; slot < shadow.slot_count; slot += 1u) {
        let light = slot_weight(slot, at);
        if light <= 0.0 {
            continue;
        }
        total += light;
        let rank = select(light, light * TAKEOVER_RATIO, any(holding(kept_slots, slot)));
        // The light goes before the first it outranks; those after it move down one, the last leaving the ranking.
        let outranks = vec4<f32>(rank) > ranks;
        let after = vec4<bool>(false, outranks.xyz);
        let moves = outranks & after;
        let goes = outranks & !after;
        left_out = max(left_out, select(light, lights.w, outranks.w));
        slots = select(select(slots, vec4<u32>(slots.x, slots.xyz), moves), vec4<u32>(slot), goes);
        ranks = select(select(ranks, vec4<f32>(ranks.x, ranks.xyz), moves), vec4<f32>(rank), goes);
        lights = select(select(lights, vec4<f32>(lights.x, lights.xyz), moves), vec4<f32>(light), goes);
    }
    // The lights beyond `max_lights` are the preset's choice, not the level's: they leave the place uncrowded.
    var chosen = select(slots, vec4<u32>(NO_SLOT), CHANNEL_INDICES >= vec4<u32>(shadow.max_lights));
    // In the order of their slots, those naming none last: a sorting network of four.
    chosen = vec4<u32>(min(chosen.xz, chosen.yw), max(chosen.xz, chosen.yw)).xzyw;
    chosen = vec4<u32>(min(chosen.xy, chosen.zw), max(chosen.xy, chosen.zw));
    chosen = vec4<u32>(chosen.x, min(chosen.y, chosen.z), max(chosen.y, chosen.z), chosen.w);
    let is_crowded = left_out >= CROWDED_SHARE * total && left_out > 0.0;
    return packed_slots(chosen) | select(0u, CROWDED, is_crowded);
}

// The slots of the pixel of the shadows at `position` (its center), showing a surface of `front` that moved by
// `motion`, at the previous frame: its nearest pixel then, if it showed the same surface; otherwise none.
fn kept_slots(position: vec2<f32>, front: f32, motion: vec2<f32>) -> u32 {
    if shadow.has_history == 0u {
        return NO_SLOTS;
    }
    let size = vec2<f32>(textureDimensions(previous_slots));
    let previous = previous_of(position, size, front, motion);
    let cell = vec2<i32>(floor(previous.position));
    if any(cell < vec2<i32>(0)) || any(cell >= vec2<i32>(size)) {
        return NO_SLOTS;
    }
    if !is_same_surface(textureLoad(previous_depths, cell, 0).r, previous.depth) {
        return NO_SLOTS;
    }
    return textureLoad(previous_slots, cell, 0).r;
}

// What the march finds of a pixel of the shadows: the visibility of each channel's light, and whose.
struct Found {
    @location(0) visibility: vec4<f32>,
    @location(1) slots: u32,
}

@fragment
fn fragment_main(@builtin(position) position: vec4<f32>) -> Found {
    let cell = vec2<i32>(position.xy);
    let front = textureLoad(depths, cell, 0).r;
    if front >= FAR_DEPTH {
        return Found(vec4<f32>(1.0), NO_SLOTS);
    }
    let guide_texel = textureLoad(guide, cell, 0);
    let normal = octahedral_decode(guide_texel.rg);
    let size = vec2<f32>(textureDimensions(depth_target));
    let at = world_position(screen_position(position.xy), size, front);
    let slots = chosen_slots(at, kept_slots(position.xy, front, guide_texel.ba));
    if (slots & CROWDED) != 0u && all(vec2<u32>(cell) % CROWDED_SAMPLE_SPACING == vec2<u32>(0u)) {
        atomicAdd(&crowded_places, 1u);
    }
    let noise = shadow_noise(position.xy);
    var visibility = vec4<f32>(1.0);
    for (var channel = 0u; channel < SHADOW_CHANNELS; channel += 1u) {
        let slot = slot_of(slots, channel);
        if slot != NO_SLOT {
            visibility[channel] = slot_visibility(slot, at, normal, size, noise);
        }
    }
    return Found(visibility, slots);
}
