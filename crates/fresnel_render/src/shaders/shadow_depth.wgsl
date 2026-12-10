// The first pass of the shadows (`shadow_pass.rs`): what the screen shows, brought to the shadows' resolution. For
// each of their pixels, the nearest of the screen pixels it covers stands for them all: its depth, the front, and
// its normal and motion, the guide of the passes after it; the back is the farthest that the nearest's model, and
// whatever overlaps it in depth, reaches behind them. A thin caster is never lost, and what lies behind it, its
// interval apart (the floor behind a leg), does not fill the space between them. Follows `view.wgsl`,
// `octahedral.wgsl`, `screen_triangle.wgsl`, `gbuffer.wgsl`, `thickness.wgsl`, `shadow_settings.wgsl` and
// `shadow_group.wgsl`.


// What the pass writes of each pixel of the shadows.
struct Cell {
    // The front and the back of what it shows, as depth buffer values: `FAR_DEPTH` twice where nothing was drawn.
    @location(0) depth: vec4<f32>,
    // The nearest's normal in the octahedral mapping, and its motion, as the G-buffer holds them.
    @location(1) guide: vec4<f32>,
}

// How far behind the front of what `pixel` shows its model reaches, as depth buffer values.
fn thickness_depth(pixel: vec2<i32>) -> f32 {
    return decode_thickness(load_thickness(pixel), shadow.thickness_m) * shadow.depth_per_meter;
}

@fragment
fn fragment_main(@builtin(position) position: vec4<f32>) -> Cell {
    let scale = i32(shadow.scale);
    let count = scale * scale;
    let first = vec2<i32>(position.xy) * scale;
    let last = vec2<i32>(textureDimensions(depth_target)) - 1;
    // The front and the back of each pixel covered, 2 × 2 at most, read once (nothing drawn beyond those covered);
    // the nearest.
    var fronts = vec4<f32>(FAR_DEPTH);
    var backs = vec4<f32>(FAR_DEPTH);
    var nearest = 0;
    for (var index = 0; index < count; index++) {
        let pixel = min(first + vec2<i32>(index % scale, index / scale), last);
        let depth = load_depth(pixel);
        fronts[index] = depth;
        backs[index] = depth + thickness_depth(pixel);
        if depth < fronts[nearest] {
            nearest = index;
        }
    }
    let front = fronts[nearest];
    if front >= FAR_DEPTH {
        return Cell(vec4<f32>(FAR_DEPTH, FAR_DEPTH, 0.0, 0.0), vec4<f32>(0.0));
    }
    // The nearest's interval, grown by those overlapping it: each round takes in the next, at most one per pixel.
    var back = backs[nearest];
    for (var round = 1; round < count; round++) {
        for (var index = 0; index < count; index++) {
            if fronts[index] < FAR_DEPTH && fronts[index] <= back {
                back = max(back, backs[index]);
            }
        }
    }
    let nearest_pixel = min(first + vec2<i32>(nearest % scale, nearest / scale), last);
    return Cell(vec4<f32>(front, back, 0.0, 0.0), textureLoad(normal_target, nearest_pixel, 0));
}
