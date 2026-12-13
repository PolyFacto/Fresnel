// The grid an editor shows on the scene's picture (`grid_pass.rs`, ADR 0077), blended over the frame's image: the
// lines between the cells of a horizontal plane, out to the view's edges, a brighter one every `MAJOR_EVERY_CELLS`
// cells, and the world's axes through the origin. Where a sprite stands in front of the plane, the grid shows
// faintly through it. Follows `view.wgsl`, `screen_triangle.wgsl`, `octahedral.wgsl` and `gbuffer.wgsl`.

// The grid (`GpuGrid` in `grid_pass.rs`).
struct Grid {
    // `x`: the plane's height, meters; `y`: a cell's side, meters; `zw` unused.
    plane: vec4<f32>,
}

@group(2) @binding(0)
var<uniform> grid: Grid;

// How many cells apart the brighter lines are, then the lines of the next level up.
const MAJOR_EVERY_CELLS: f32 = 10.0;
// The levels of lines: every cell, every `MAJOR_EVERY_CELLS` cells, every `MAJOR_EVERY_CELLS`² cells; a level
// shows while its lines stand far enough apart on the screen.
const LEVELS: i32 = 3;
// Below this many pixels between them, a level's lines are gone; from `LEVEL_SHOWN_PX` on they show fully.
const LEVEL_GONE_PX: f32 = 6.0;
const LEVEL_SHOWN_PX: f32 = 24.0;
// The width of the lines, in pixels.
const LINE_WIDTH_PX: f32 = 1.0;
// The width of the world's axes, in pixels.
const AXIS_WIDTH_PX: f32 = 2.0;
// The lines' color, linear: a white, faint between single cells, brighter every `MAJOR_EVERY_CELLS` cells. Blended in
// linear light, a little covers a lot: 4 % over black shows as a grey of 22 % once encoded.
const LINE_COLOR: vec3<f32> = vec3<f32>(1.0, 1.0, 1.0);
const MINOR_OPACITY: f32 = 0.04;
const MAJOR_OPACITY: f32 = 0.1;
// The world's axes, linear: X red, Y green, as Blender and Unreal draw them.
const X_AXIS_COLOR: vec4<f32> = vec4<f32>(0.9, 0.1, 0.13, 0.75);
const Y_AXIS_COLOR: vec4<f32> = vec4<f32>(0.25, 0.7, 0.05, 0.75);
// How much of the grid shows where a sprite stands in front of the plane.
const HIDDEN_OPACITY: f32 = 0.3;
// How far in front of the plane a surface must stand to hide it, in meters: what lies on the plane (a floor at its
// height, its grain) does not.
const HIDDEN_MARGIN_M: f32 = 0.01;

// Where the ray through the clip space's `clip` point meets the grid's plane, in the world, and how far along it
// from the near plane (0) to the far plane (1).
fn on_plane(clip: vec2<f32>) -> vec4<f32> {
    let near = view.inverse_view_projection * vec4<f32>(clip, 0.0, 1.0);
    let far = view.inverse_view_projection * vec4<f32>(clip, 1.0, 1.0);
    let start = near.xyz / near.w;
    let along = far.xyz / far.w - start;
    let reach = (grid.plane.x - start.z) / along.z;
    return vec4<f32>(start + along * reach, reach);
}

// How much of a pixel the line nearest `cells` covers, along one axis, for lines every `spacing` cells between the
// cells (half a cell from their centers), where a pixel spans `cells_per_px` cells, `width_px` pixels wide.
fn line_coverage(cells: f32, spacing: f32, cells_per_px: f32, width_px: f32) -> f32 {
    let from_line = abs(fract((cells - 0.5) / spacing + 0.5) - 0.5) * spacing;
    return clamp(width_px * 0.5 + 0.5 - from_line / cells_per_px, 0.0, 1.0);
}

// How much of a pixel the axis at `meters` from it covers, a pixel spanning `meters_per_px`.
fn axis_coverage(meters: f32, meters_per_px: f32) -> f32 {
    return clamp(AXIS_WIDTH_PX * 0.5 + 0.5 - abs(meters) / meters_per_px, 0.0, 1.0);
}

// `top` over `bottom`, both of alpha not premultiplied.
fn over(top: vec4<f32>, bottom: vec4<f32>) -> vec4<f32> {
    let alpha = top.a + bottom.a * (1.0 - top.a);
    if alpha <= 0.0 {
        return vec4<f32>(0.0);
    }
    let color = top.rgb * top.a + bottom.rgb * bottom.a * (1.0 - top.a);
    return vec4<f32>(color / alpha, alpha);
}

// Blended over the scene's image: the grid's lines and axes where the plane shows, faintly where a sprite stands in
// front of it, nothing where the camera does not see the plane.
@fragment
fn fragment_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let size = vec2<f32>(textureDimensions(depth_target));
    let clip = vec2<f32>(position.x / size.x * 2.0 - 1.0, 1.0 - position.y / size.y * 2.0);
    // The lines are drawn where the camera stands, without the jitter: still as the picture settles. The depth is
    // compared where the jittered G-buffer sampled.
    let steady = on_plane(clip + view.jitter.xy);
    let sampled = on_plane(clip);
    let cells = steady.xy / grid.plane.y;
    // Before any branch: derivatives need every pixel of a quad.
    let cells_per_px = vec2<f32>(
        length(vec2<f32>(dpdx(cells.x), dpdy(cells.x))),
        length(vec2<f32>(dpdx(cells.y), dpdy(cells.y))),
    );
    if !(sampled.w >= 0.0 && sampled.w <= 1.0) || any(cells_per_px <= vec2<f32>(0.0)) {
        return vec4<f32>(0.0);
    }
    var lines = 0.0;
    var spacing = 1.0;
    for (var level = 0; level < LEVELS; level++) {
        let shown = smoothstep(LEVEL_GONE_PX, LEVEL_SHOWN_PX, spacing / max(cells_per_px.x, cells_per_px.y));
        let coverage = max(
            line_coverage(cells.x, spacing, cells_per_px.x, LINE_WIDTH_PX),
            line_coverage(cells.y, spacing, cells_per_px.y, LINE_WIDTH_PX),
        );
        let opacity = select(MAJOR_OPACITY, MINOR_OPACITY, level == 0);
        lines = max(lines, coverage * shown * opacity);
        spacing *= MAJOR_EVERY_CELLS;
    }
    let meters_per_px = cells_per_px * grid.plane.y;
    let x_axis = X_AXIS_COLOR * vec4<f32>(1.0, 1.0, 1.0, axis_coverage(steady.y, meters_per_px.y));
    let y_axis = Y_AXIS_COLOR * vec4<f32>(1.0, 1.0, 1.0, axis_coverage(steady.x, meters_per_px.x));
    let marks = over(y_axis, over(x_axis, vec4<f32>(LINE_COLOR, lines)));
    let plane_depth = (view.view_projection * vec4<f32>(sampled.xyz, 1.0)).z;
    let shown_depth = load_depth(vec2<i32>(position.xy));
    let is_hidden = plane_depth > shown_depth + HIDDEN_MARGIN_M * view.forward.w;
    return marks * vec4<f32>(1.0, 1.0, 1.0, select(1.0, HIDDEN_OPACITY, is_hidden));
}
