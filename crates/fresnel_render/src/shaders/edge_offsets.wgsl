// Where a sprite's edge passes near a pixel, as the G-buffer records it for the edge anti-aliasing from coverage:
// `sprites.wgsl` writes it, `coverage.wgsl` reads it. The offset from the pixel's center to the sprite's edge, in
// pixels, toward the side outside the sprite: across the screen in the albedo's alpha, down it in the ORM's alpha.
// Under half a pixel, the edge cuts the pixel, which shows its neighbor's color on the rest; over half a pixel, it
// cuts the neighbor, which shows this pixel's color on that part.

// Farthest offset recorded, pixels.
const EDGE_REACH_PX: f32 = 1.0;
// Half a pixel: where a pixel's border lies from its center.
const PIXEL_BORDER_PX: f32 = 0.5;
// The offset recorded where no edge passes: on the pixel's border, which neither it nor its neighbor blends across.
const NO_EDGE_OFFSET_PX: f32 = PIXEL_BORDER_PX;

// The 8-bit values of the G-buffer's alphas: offset 0 is stored as `EDGE_STORED_CENTER`, so that every offset of a
// quarter of a pixel, no edge's above all, reads back exact.
const EDGE_STORED_LEVELS: f32 = 255.0;
const EDGE_STORED_CENTER: f32 = 128.0;

// `offset`, from -`EDGE_REACH_PX` to `EDGE_REACH_PX`, as the G-buffer stores it: from 0 to 1.
fn encode_edge_offset(offset: f32) -> f32 {
    return (offset / EDGE_REACH_PX + 1.0) * EDGE_STORED_CENTER / EDGE_STORED_LEVELS;
}

// The offset the G-buffer stores as `stored` (`encode_edge_offset`).
fn decode_edge_offset(stored: f32) -> f32 {
    return (stored * EDGE_STORED_LEVELS / EDGE_STORED_CENTER - 1.0) * EDGE_REACH_PX;
}
