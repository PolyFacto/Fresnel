// The lighting pass: lights each opaque pixel of the sprites, from what the opaque pass wrote
// into the buffers of the lighting and the depth buffer (`lighting.rs`), into the HDR target, by
// the ambient light and the dynamic lights. The vertex shader that covers the target,
// `fullscreen.wgsl`, the mapping of the depths, `depth.wgsl`, the rays through the depth buffer,
// `ray.wgsl`, which binds it, the PBR model, `pbr.wgsl`, and the dynamic lights, `lights.wgsl`,
// are put before this source.

@group(0) @binding(0) var<uniform> ambient: Ambient;
// The linear colours of the images of the opaque pixels, of alpha 1 where an opaque pixel is
// drawn and 0 elsewhere.
@group(0) @binding(1) var albedo_buffer: texture_2d<f32>;
// Their normals, in the space of the camera, encoded as in a normal map.
@group(0) @binding(2) var normal_buffer: texture_2d<f32>;
// Their ambient occlusion, roughness and metallic.
@group(0) @binding(3) var orm_buffer: texture_2d<f32>;
// The depth buffer of the opaque pass is at binding 4 (`ray.wgsl`).

@fragment
fn fragment(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let texel = vec2<i32>(position.xy);
    let albedo = textureLoad(albedo_buffer, texel, 0);
    // No opaque pixel here: the background the pass is cleared to stays.
    if albedo.a == 0.0 {
        discard;
    }
    let normal = decode_normal(textureLoad(normal_buffer, texel, 0).rgb);
    let orm = textureLoad(orm_buffer, texel, 0).rgb;
    let depth = depth_from_buffer(textureLoad(depth_buffer, texel, 0));
    let light = ambient_light(ambient, albedo.rgb, normal, orm)
        + dynamic_light(position.xy, depth, albedo.rgb, normal, orm);
    return vec4<f32>(light, 1.0);
}
