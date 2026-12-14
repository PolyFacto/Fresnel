// Where a pixel of the shadows stood at the previous frame (`shadow_pass.rs`, ADR 0053, ADR 0083): found through the
// motion the G-buffer holds, then checked against the depth it had there, so that what was hidden before (a floor
// behind a character walking by) takes nothing of what stood in front of it. Read by the march, which keeps the
// lights a place cast the shadows of, and by the temporal pass, which blends their history. Follows `view.wgsl`,
// `gbuffer.wgsl` and `shadow_settings.wgsl`.

// Meters by which what a pixel showed before may stand off where it stands now and still be the same thing:
// more than a walking character moves between two frames, less than what stands apart in depth (a pillar and the
// floor behind it).
const SAME_SURFACE_M: f32 = 0.15;

// Where a pixel of the shadows stood at the previous frame: its position in the shadows' pixels then, and the depth
// buffer's value it had there if it did not move.
struct Previous {
    position: vec2<f32>,
    depth: f32,
}

// Where the pixel of the shadows at `position` (its center, in the shadows' pixels, of `size` of them), showing a
// surface of `front` that moved by `motion` across the screen (a share of it) since the previous frame, stood then.
fn previous_of(position: vec2<f32>, size: vec2<f32>, front: f32, motion: vec2<f32>) -> Previous {
    let screen = vec2<f32>(textureDimensions(depth_target));
    let world = world_position(screen_position(position), screen, front);
    let previous_clip = view.previous_view_projection * vec4<f32>(world, 1.0);
    let previous_uv = position / size - motion;
    return Previous(previous_uv * size, previous_clip.z / previous_clip.w);
}

// Whether a pixel of the previous frame of depth `was` showed the surface expected there, of depth `expected`.
fn is_same_surface(was: f32, expected: f32) -> bool {
    return abs(was - expected) <= SAME_SURFACE_M * shadow.depth_per_meter;
}
