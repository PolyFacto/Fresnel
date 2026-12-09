// Edge anti-aliasing from coverage (`smoothing_pass.rs`): each pixel an edge of a sprite cuts blended with its
// neighbor across the edge, by how much of it the sprite covers, as the G-buffer records where the edge passes
// (`edge_offsets.wgsl`). The edge belongs to the nearer of the two pixels: the farther one's color fills what the
// nearer one's sprite leaves uncovered. Reads the frame's image, sRGB-encoded (`anti_aliasing_pass.rs`); dithers the
// result into the surface. Follows `screen_triangle.wgsl`, `octahedral.wgsl`, `gbuffer.wgsl`, `dither.wgsl` and
// `edge_offsets.wgsl`.

@group(0) @binding(0)
var image_sampler: sampler;
@group(0) @binding(1)
var image: texture_2d<f32>;

// Screen axes, across then down, in pixels.
const AXES: array<vec2<i32>, 2> = array<vec2<i32>, 2>(vec2<i32>(1, 0), vec2<i32>(0, 1));
// Neighbors' sides along an axis.
const SIDES: array<i32, 2> = array<i32, 2>(-1, 1);

// The offsets to the edges the G-buffer records at `pixel`, across and down.
fn edge_offsets_at(pixel: vec2<i32>) -> vec2<f32> {
    return vec2<f32>(
        decode_edge_offset(textureLoad(albedo_target, pixel, 0).a),
        decode_edge_offset(textureLoad(orm_target, pixel, 0).a),
    );
}

// `pixel` held within the image, `size` pixels.
fn clamped(pixel: vec2<i32>, size: vec2<i32>) -> vec2<i32> {
    return clamp(pixel, vec2<i32>(0), size - 1);
}

@fragment
fn fragment_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(image));
    let pixel = vec2<i32>(position.xy);
    let depth = load_depth(pixel);
    let offsets = edge_offsets_at(pixel);
    var color = textureLoad(image, pixel, 0).rgb;
    for (var axis = 0u; axis < 2u; axis++) {
        // Its own edge: the neighbor behind it shows on the part its sprite leaves uncovered.
        // Sampled between the two: blended by the share of the pixel uncovered, none along the axis the edge does
        // not cross (`edge_offsets.wgsl`).
        let own_offset = offsets[axis];
        let direction = i32(sign(own_offset)) * AXES[axis];
        let uncovered = max(PIXEL_BORDER_PX - abs(own_offset), 0.0);
        let is_cut = depth < FAR_DEPTH && uncovered > 0.0;
        if is_cut && load_depth(clamped(pixel + direction, size)) > depth {
            let uv = (position.xy + uncovered * vec2<f32>(direction)) / vec2<f32>(size);
            color = textureSampleLevel(image, image_sampler, uv, 0.0).rgb;
        }
        // Its neighbors' edges: a sprite nearer than it covers part of it.
        for (var index = 0u; index < 2u; index++) {
            let side = SIDES[index];
            let neighbor = clamped(pixel + side * AXES[axis], size);
            let offset = edge_offsets_at(neighbor)[axis];
            let is_toward_pixel = i32(sign(offset)) == -side;
            let covered = max(abs(offset) - PIXEL_BORDER_PX, 0.0);
            if is_toward_pixel && load_depth(neighbor) < depth {
                color = mix(color, textureLoad(image, neighbor, 0).rgb, covered);
            }
        }
    }
    return vec4<f32>(dither_encoded(color, pixel), 1.0);
}
