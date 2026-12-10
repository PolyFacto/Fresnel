// The hidden layer of the shadows (`shadow_pass.rs`, ADR 0054): the sprites drawn again at the shadows' resolution,
// keeping at each pixel of the shadows the nearest surface behind the back of what the screen shows there
// (`shadow_depth.wgsl`), its front and its back, for the march to find what the screen hides (a pillar behind a
// character passing in front of it). Draws with the sprites' vertex shader, against a depth buffer of its own, which
// keeps the nearest. Follows `view.wgsl`, `octahedral.wgsl`, `thickness.wgsl`, `sprites.wgsl`,
// `shadow_settings.wgsl` and `shadow_group.wgsl`.

// The front and the back of what the screen shows, at the shadows' resolution (`shadow_depth.wgsl`).
@group(2) @binding(1)
var depths: texture_2d<f32>;

// What a sprite leaves of a pixel of the shadows: the front and the back of its surface there, as depth buffer
// values, and its depth for the depth test.
struct HiddenPixel {
    @location(0) front_back: vec4<f32>,
    @builtin(frag_depth) depth: f32,
}

// The pixel of the shadows at `position` of a surface at `depth`, as a depth buffer value, reaching `thickness_m`
// behind it; discarded unless it lies behind the back of what the screen shows there by more than
// `SHADOW_DEPTH_BIAS_M`: the screen shows it already.
fn hidden_pixel(position: vec2<f32>, depth: f32, thickness_m: f32) -> HiddenPixel {
    let shown_back = textureLoad(depths, vec2<i32>(position), 0).g;
    if depth <= shown_back + SHADOW_DEPTH_BIAS_M * shadow.depth_per_meter {
        discard;
    }
    let back = depth + thickness_m * shadow.depth_per_meter;
    return HiddenPixel(vec4<f32>(depth, back, 0.0, 0.0), depth);
}

// A plain sprite: flat at its anchor's depth, `Shadows::thickness_m` thick.
@fragment
fn fragment_hidden_plain(fragment: Fragment) -> HiddenPixel {
    let albedo = textureSample(albedo_texture, sprite_sampler, fragment.uv);
    if albedo.a < COVERAGE_THRESHOLD {
        discard;
    }
    return hidden_pixel(fragment.clip_position.xy, fragment.clip_position.z, shadow.thickness_m);
}

// A packed sprite: each pixel at the depth and as thick as its depth layers give.
@fragment
fn fragment_hidden_packed(fragment: Fragment) -> HiddenPixel {
    let albedo = sample_page(albedo_texture, fragment);
    let place = packed_depth(fragment);
    if albedo.a < COVERAGE_THRESHOLD {
        discard;
    }
    return hidden_pixel(fragment.clip_position.xy, place.depth, place.thickness_m);
}
