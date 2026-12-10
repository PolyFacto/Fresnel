// The thickness of what a pixel of the G-buffer shows, in the alpha of its ORM target (`gbuffer.rs`): how far the
// model it belongs to reaches behind it along the view, which the shadows read (`shadows.wgsl`). Written by the
// sprites (`sprites.wgsl`), read by the lighting.
//
// Stored as the square root of its share of `MAX_THICKNESS_M`, finer for thin things (under a centimeter at
// 10 cm, 2.5 cm at 1 m); 0 where it is unknown (plain sprites), for the shadows to assume it.

// The thickest stored, meters: what lies further behind counts as this.
const MAX_THICKNESS_M: f32 = 8.0;
// What stores an unknown thickness.
const UNKNOWN_THICKNESS: f32 = 0.0;
// The least a known thickness stores: one 8-bit step, never taken for unknown.
const LEAST_KNOWN_THICKNESS: f32 = 1.0 / 255.0;

// What stores `thickness_m`.
fn encode_thickness(thickness_m: f32) -> f32 {
    return max(sqrt(saturate(thickness_m / MAX_THICKNESS_M)), LEAST_KNOWN_THICKNESS);
}

// The thickness `stored` stores, meters, or `assumed_m` where it is unknown.
fn decode_thickness(stored: f32, assumed_m: f32) -> f32 {
    return select(stored * stored * MAX_THICKNESS_M, assumed_m, stored == UNKNOWN_THICKNESS);
}
